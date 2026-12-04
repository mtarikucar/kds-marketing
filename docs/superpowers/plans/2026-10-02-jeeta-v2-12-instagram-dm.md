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

### Task 1: Branch, the Instagram experiment gate and the shared decision reader

**Files:**
- Create: `v2/tools/experiments-gate/decisions.mjs`, `v2/tools/experiments-gate/check-instagram-experiments.mjs`
- Modify: `v2/tools/experiments-gate/check-device-experiments.mjs` (plan 11 Task 1: its reader moves into `decisions.mjs`; the newest recorded value of a key now wins)
- Test: `v2/services/phone/test/setup/plan12-setup.spec.ts`

**Interfaces:**
- Consumes: `docs/v2/device-experiments.md` (plan 05 Task 26: decision lines `- \`<key>\`: \`<value>\`` printed by `toMarkdown`, and the decision table); plan 11 Task 1's `v2/tools/experiments-gate/check-device-experiments.mjs`.
- Produces: branch `feat/v2-12-instagram-dm`; `decisionOf(doc: string, key: string): string` (`'—'` while unrecorded; the newest recorded line wins, a later real value over an earlier `not-run`) and `readExperimentsDoc(): string` (honours `DEVICE_EXPERIMENTS_MD`) in `decisions.mjs` (also imported by plan 14 Task 1's `check-hardening-experiments.mjs`, which takes no `--file` and reads `DEVICE_EXPERIMENTS_MD` through it); the gate `node tools/experiments-gate/check-instagram-experiments.mjs` printing sixteen `BRANCH <key> <value>` lines, one `RUN Task <n> (<condition>)` line per contingency to run, and `RECORD-CASES <cases>` (Task 20's `--cases`), exit 1 while a key is `—` or `D-NEWLINE-SENDS-IG` is `not-run`.

- [ ] **Step 0: Branch**

Run from the repository root (plans 01a–11 are merged into `main`; the owner has recorded experiments 2, 3, 5 — once
with `--newline` — and 6 after the risk acceptance, plan 05 Task 26 step 6):

```bash
git switch main && git pull --ff-only && git switch -c feat/v2-12-instagram-dm
```

Expected: `Switched to a new branch 'feat/v2-12-instagram-dm'`.

- [ ] **Step 1: Write the failing test**

`v2/services/phone/test/setup/plan12-setup.spec.ts`:

```ts
// v2/services/phone/test/setup/plan12-setup.spec.ts — plan 12's experiment gate (PLAN-RULES 17) and the shared reader
// plan 11's gate now imports.
import { spawnSync } from 'node:child_process';
import { mkdtempSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

const V2 = join(__dirname, '..', '..', '..', '..');
const GATE = join(V2, 'tools', 'experiments-gate');

function runDoc(script: string, text: string): { status: number | null; out: string } {
  const dir = mkdtempSync(join(tmpdir(), 'plan12-gate-'));
  const doc = join(dir, 'device-experiments.md');
  writeFileSync(doc, text);
  const r = spawnSync(process.execPath, [join(GATE, script)], { env: { ...process.env, DEVICE_EXPERIMENTS_MD: doc }, encoding: 'utf8' });
  return { status: r.status, out: r.stdout };
}
const run = (script: string, decisions: Record<string, string>): { status: number | null; out: string } =>
  runDoc(script, ['# Device experiments', '', ...Object.entries(decisions).map(([k, v]) => `- \`${k}\`: \`${v}\``), ''].join('\n'));

const RECORDED: Record<string, string> = {
  'D-NOTIF-STABLE-ID-IG': 'shortcut', 'D-NOTIF-TEXT-IN-DUMP-IG': 'yes', 'D-NOTIF-TIME-IN-DUMP-IG': 'yes',
  'D-NOTIF-EDIT-IG': 'no-record', 'D-NOTIF-DELETE-IG': 'no-record', 'D-NOTIF-REACTION-IG': 'record',
  'D-NOTIF-MISSED-CALL-IG': 'no-record', 'D-NOTIF-VOICE-NOTE-IG': 'record',
  'D-OPEN-CHAT-NOTIFIES-IG': 'yes', 'D-MUTED-CHAT-NOTIFIES-IG': 'no',
  'D-SETVALUE-EXACT-IG': 'yes', 'D-SETVALUE-ENABLES-SEND-IG': 'yes', 'D-MAX-TEXT-IG': '1000', 'D-NEWLINE-SENDS-IG': 'no',
  'D-IG-LITE-DRIVABLE': 'yes', 'D-IG-PROBE-APP': 'lite',
};

describe('plan 12 experiment gate', () => {
  it('prints every Instagram branch and the cases to record, and passes when all are recorded', () => {
    const r = run('check-instagram-experiments.mjs', RECORDED);
    expect(r.status).toBe(0);
    expect(r.out).toContain('BRANCH D-NOTIF-STABLE-ID-IG shortcut\n');
    expect(r.out).toContain('BRANCH D-IG-PROBE-APP lite\n');
    expect(r.out.match(/^BRANCH /gm)).toHaveLength(16);
    expect(r.out).toContain('RECORD-CASES photo,reaction,voice\n');
    expect(r.out).not.toContain('RUN ');
  });

  it('names the contingency task of each recorded condition', () => {
    const r = run('check-instagram-experiments.mjs', {
      ...RECORDED, 'D-NOTIF-STABLE-ID-IG': 'none', 'D-IG-PROBE-APP': 'work-profile', 'D-SETVALUE-EXACT-IG': 'no',
      'D-SETVALUE-ENABLES-SEND-IG': 'unclear', 'D-MAX-TEXT-IG': '640', 'D-NEWLINE-SENDS-IG': 'yes',
    });
    expect(r.status).toBe(0);
    for (const t of ['Task 25', 'Task 26', 'Task 27', 'Task 28', 'Task 29', 'Task 30']) expect(r.out).toContain(`RUN ${t} (`);
  });

  it('fails while a key is not recorded, and while the newline case was never run', () => {
    const { 'D-IG-PROBE-APP': _omitted, ...without } = RECORDED;
    expect(run('check-instagram-experiments.mjs', without).status).toBe(1);
    expect(run('check-instagram-experiments.mjs', { ...RECORDED, 'D-NEWLINE-SENDS-IG': 'not-run' }).status).toBe(1);
  });

  it("plan 11's gate reads the same file through the shared reader", () => {
    const r = run('check-device-experiments.mjs', { 'D-NOTIF-STABLE-ID-IG': 'shortcut' });
    expect(r.out).toContain('BRANCH D-NOTIF-STABLE-ID-IG shortcut\n');
    expect(r.status).toBe(1);
  });

  it('an experiment run twice: the newer block wins, and exp5 --newline beats the plain run\'s not-run', () => {
    const lines = Object.entries(RECORDED).map(([k, v]) => `- \`${k}\`: \`${v}\``);
    const doc = ['# Device experiments', '## Experiment 2', '- `D-NOTIF-STABLE-ID-IG`: `none`', '## Experiment 5',
      '- `D-NEWLINE-SENDS-IG`: `not-run`', ...lines.filter((l) => !l.includes('D-NEWLINE-SENDS-IG') && !l.includes('D-NOTIF-STABLE-ID-IG')),
      '## Experiment 5 (--newline)', '- `D-NEWLINE-SENDS-IG`: `yes`', '## Experiment 2 (again, plan 12 Task 25 Step 2)', '- `D-NOTIF-STABLE-ID-IG`: `tag`', ''].join('\n');
    const r = runDoc('check-instagram-experiments.mjs', doc);
    expect(r.status).toBe(0);
    expect(r.out).toContain('BRANCH D-NEWLINE-SENDS-IG yes\n');
    expect(r.out).toContain('BRANCH D-NOTIF-STABLE-ID-IG tag\n');
    expect(r.out).toContain('RUN Task 30 (');
    expect(r.out).not.toContain('RUN Task 25 (');
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs test/setup/plan12-setup.spec.ts`

Expected: FAIL — 5 failed: the first three and the fifth, the first with `expect(received).toBe(expected) Expected: 0
Received: 1` (node cannot find `check-instagram-experiments.mjs`); the fourth too, because plan 11's gate still reads
the real results file and ignores `DEVICE_EXPERIMENTS_MD`.

- [ ] **Step 3: Implement**

`v2/tools/experiments-gate/decisions.mjs`:

```js
// v2/tools/experiments-gate/decisions.mjs — reads one recorded decision out of docs/v2/device-experiments.md (plan 05
// Task 26). Moved out of plan 11's check-device-experiments.mjs so plan 12's gate reads keys the same way; one change:
// when an experiment was run more than once, the newest recorded value wins (plan 11 read the first one, which made
// exp5's `--newline` run — pasted after the plain run's `not-run` — invisible).
// A key's value is read from the decision line its experiment printed (`- \`<key>\`: \`<value>\``, plan 05 toMarkdown) —
// exact per key — and only when there is none from the decision table's "Recorded value" cell (a twin row such as
// `D-NOTIF-TEXT-IN-DUMP-WA`, `-IG` holds both apps in one cell, which cannot tell them apart).
import { readFileSync } from 'node:fs';
import { join } from 'node:path';

/** The results file; DEVICE_EXPERIMENTS_MD overrides the path (the gates' own tests only: plan 12's, plan 14's). */
export function readExperimentsDoc() {
  const path = process.env.DEVICE_EXPERIMENTS_MD ?? join(import.meta.dirname, '..', '..', '..', 'docs', 'v2', 'device-experiments.md');
  return readFileSync(path, 'utf8');
}

const cells = (row) => row.split(/(?<!\\)\|/).slice(1, -1).map((c) => c.trim());
const unquote = (v) => v.replace(/`/g, '').trim();
const escape = (s) => s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');

/** The LAST decision line of `key` that is not `not-run` (else the last one): an experiment run again — exp5 once
 *  without and once with `--newline` (plan 05 runbook §9), exp2 re-run by Task 25 — is pasted below the earlier block,
 *  and the newer, real answer must win over the earlier block's value. */
function decisionLine(doc, key) {
  const values = [...doc.matchAll(new RegExp('^- `' + escape(key) + '`: `([^`]*)`\\s*$', 'gm'))].map((m) => m[1].trim());
  return values.filter((v) => v !== 'not-run').at(-1) ?? values.at(-1) ?? null;
}

function tableCell(doc, key) {
  const twin = /-(WA|IG)$/.exec(key);
  const wa = twin === null ? key : key.replace(/-(WA|IG)$/, '-WA');
  const row = doc.split('\n').find((l) => {
    if (!l.startsWith('| `')) return false;
    const first = cells(l)[0] ?? '';
    return first.includes('`' + key + '`') || (twin !== null && twin[1] === 'IG' && first.includes('`' + wa + '`') && first.includes('`-IG`'));
  });
  return row === undefined ? null : unquote(cells(row)[5] ?? '');
}

/** The recorded value of `key`, or '—' while it is not recorded. */
export function decisionOf(doc, key) {
  const value = decisionLine(doc, key) ?? tableCell(doc, key) ?? '';
  return value === '' ? '—' : value;
}
```

`v2/tools/experiments-gate/check-instagram-experiments.mjs`:

```js
#!/usr/bin/env node
// v2/tools/experiments-gate/check-instagram-experiments.mjs — plan 12's gate on docs/v2/device-experiments.md (plan 05
// Task 26). Prints the recorded branch of every Instagram key plan 12 reads, the contingency tasks those values start
// (PLAN-RULES 17) and the notification cases the owner's recording captures (Task 20, `rec-ig business --cases`). Exits 1 while a
// key is `—`, or while D-NEWLINE-SENDS-IG is `not-run` (experiment 5 must be run once with `--newline`).
import { decisionOf, readExperimentsDoc } from './decisions.mjs';

const doc = readExperimentsDoc();
const KEYS = [
  'D-NOTIF-STABLE-ID-IG', 'D-NOTIF-TEXT-IN-DUMP-IG', 'D-NOTIF-TIME-IN-DUMP-IG',
  'D-NOTIF-EDIT-IG', 'D-NOTIF-DELETE-IG', 'D-NOTIF-REACTION-IG', 'D-NOTIF-MISSED-CALL-IG', 'D-NOTIF-VOICE-NOTE-IG',
  'D-OPEN-CHAT-NOTIFIES-IG', 'D-MUTED-CHAT-NOTIFIES-IG',
  'D-SETVALUE-EXACT-IG', 'D-SETVALUE-ENABLES-SEND-IG', 'D-MAX-TEXT-IG', 'D-NEWLINE-SENDS-IG',
  'D-IG-LITE-DRIVABLE', 'D-IG-PROBE-APP',
];

const value = Object.fromEntries(KEYS.map((k) => [k, decisionOf(doc, k)]));
let missing = 0;
for (const key of KEYS) {
  const v = value[key];
  if (v === '—' || (key === 'D-NEWLINE-SENDS-IG' && v === 'not-run')) missing++;
  console.log(`BRANCH ${key} ${v}`);
}

const runs = [];
if (value['D-NOTIF-STABLE-ID-IG'] === 'none') runs.push('Task 25 (D-NOTIF-STABLE-ID-IG = none)');
if (value['D-IG-PROBE-APP'] === 'work-profile') runs.push('Task 26 (D-IG-PROBE-APP = work-profile)');
if (value['D-SETVALUE-EXACT-IG'] === 'no') runs.push('Task 27 (D-SETVALUE-EXACT-IG = no)');
if (value['D-SETVALUE-ENABLES-SEND-IG'] === 'no' || value['D-SETVALUE-ENABLES-SEND-IG'] === 'unclear') {
  runs.push(`Task 28 (D-SETVALUE-ENABLES-SEND-IG = ${value['D-SETVALUE-ENABLES-SEND-IG']})`);
}
const max = Number(value['D-MAX-TEXT-IG']);
if (Number.isInteger(max) && max >= 1 && max < 1000) runs.push(`Task 29 (D-MAX-TEXT-IG = ${max} < 1000)`);
if (value['D-NEWLINE-SENDS-IG'] === 'yes') runs.push('Task 30 (D-NEWLINE-SENDS-IG = yes)');
for (const r of runs) console.log(`RUN ${r}`);

// The notification cases Task 20's recording captures: the photo always; the others where experiment 2 saw a record.
const cases = ['photo'];
if (value['D-NOTIF-REACTION-IG'] === 'record') cases.push('reaction');
if (value['D-NOTIF-MISSED-CALL-IG'] === 'record') cases.push('call');
if (value['D-NOTIF-VOICE-NOTE-IG'] === 'record') cases.push('voice');
console.log(`RECORD-CASES ${cases.join(',')}`);

if (missing > 0) {
  console.log(`${missing} key(s) not recorded: run plan 05 experiments 2, 3, 5 (with --newline) and 6 first`);
  process.exit(1);
}
```

Edit `v2/tools/experiments-gate/check-device-experiments.mjs` (plan 11's gate keeps its keys and output; only its reader
moves, and a re-run experiment's newer value now wins there too):

```diff
--- a/v2/tools/experiments-gate/check-device-experiments.mjs
+++ b/v2/tools/experiments-gate/check-device-experiments.mjs
@@ -3,41 +3,20 @@
 // Task 26). Prints the recorded branch of every key plan 11 reads, one line per key (the WhatsApp and Instagram twins
 // separately); exits 1 while any of them is still `—` (spec §7.5 "Kim, ne zaman": if the owner deferred the risk
 // acceptance, experiments 2–6 run at the start of plan 11).
-// A key's value is read from the decision line its experiment printed (`- \`D-…\`: \`<value>\``, plan 05 toMarkdown) —
-// exact per key — and only when there is none from the decision table's "Recorded value" cell (a twin row such as
-// `D-NOTIF-TEXT-IN-DUMP-WA`, `-IG` holds both apps in one cell, which cannot tell them apart).
-import { readFileSync } from 'node:fs';
-import { join } from 'node:path';
+// The value of each key is read by decisions.mjs (plan 12 Task 1 moved the reader there; a key recorded twice takes
+// its newest value).
+import { decisionOf, readExperimentsDoc } from './decisions.mjs';
 
-const doc = readFileSync(join(import.meta.dirname, '..', '..', '..', 'docs', 'v2', 'device-experiments.md'), 'utf8');
+const doc = readExperimentsDoc();
 const KEYS = [
   'D-NOTIF-DUMP-MARKER', 'D-NOTIF-POLL-1HZ', 'D-NOTIF-SOURCE', 'D-NOTIF-FILTER-SUBSTRING',
   'D-NOTIF-TEXT-IN-DUMP-WA', 'D-NOTIF-TEXT-IN-DUMP-IG', 'D-NOTIF-TIME-IN-DUMP-WA', 'D-NOTIF-TIME-IN-DUMP-IG',
   'D-NOTIF-STABLE-ID-WA', 'D-NOTIF-STABLE-ID-IG', 'D-NOTIF-LONG-TEXT-CHARS-WA', 'D-NOTIF-LONG-TEXT-CHARS-IG',
 ];
-const cells = (row) => row.split(/(?<!\\)\|/).slice(1, -1).map((c) => c.trim());
-const unquote = (v) => v.replace(/`/g, '').trim();
-const escape = (s) => s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
-
-function decisionLine(key) {
-  const m = new RegExp('^- `' + escape(key) + '`: `([^`]*)`\\s*$', 'm').exec(doc);
-  return m === null ? null : m[1].trim();
-}
-function tableCell(key) {
-  const twin = /-(WA|IG)$/.exec(key);
-  const wa = twin === null ? key : key.replace(/-(WA|IG)$/, '-WA');
-  const row = doc.split('\n').find((l) => {
-    if (!l.startsWith('| `')) return false;
-    const first = cells(l)[0] ?? '';
-    return first.includes('`' + key + '`') || (twin !== null && twin[1] === 'IG' && first.includes('`' + wa + '`') && first.includes('`-IG`'));
-  });
-  return row === undefined ? null : unquote(cells(row)[5] ?? '');
-}
 
 let missing = 0;
 for (const key of KEYS) {
-  const value = decisionLine(key) ?? tableCell(key) ?? '';
-  const recorded = value === '' ? '—' : value;
+  const recorded = decisionOf(doc, key);
   if (recorded === '—') missing++;
   console.log(`BRANCH ${key} ${recorded}`);
 }
```

- [ ] **Step 4: Run it and see it pass; read the recorded branches**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs test/setup/plan12-setup.spec.ts`
Expected: `Tests: 5 passed, 5 total`.

Run from `v2/`: `node tools/experiments-gate/check-instagram-experiments.mjs; node tools/experiments-gate/check-device-experiments.mjs`

Expected: sixteen `BRANCH …` lines, the `RUN …` lines of the contingencies whose condition was recorded, one
`RECORD-CASES …` line, exit 0; plan 11's twelve `BRANCH` lines, exit 0. If the Instagram gate exits 1, stop: the owner
runs the missing experiments (runbook `v2/docs/runbooks/phone-setup.md` §7–§9, plan 05), then start again. Write the
`RUN` and `RECORD-CASES` lines down: Tasks 25 and 26 run right after Task 19, Tasks 27–30 right after Task 22, and
Task 20 records those cases.

| Recorded | Task |
|---|---|
| `D-NOTIF-STABLE-ID-IG` = `none` | Task 25 (stop) |
| `D-IG-PROBE-APP` = `work-profile` | Task 26 |
| `D-SETVALUE-EXACT-IG` = `no` | Task 27 |
| `D-SETVALUE-ENABLES-SEND-IG` = `no` or `unclear` | Task 28 |
| `D-MAX-TEXT-IG` below `1000` | Task 29 |
| `D-NEWLINE-SENDS-IG` = `yes` | Task 30 (the same `RUN Task 30` line is also the trigger for plan 08 Task 20, `SINGLE_PARAGRAPH_CHANNELS` / `toSingleParagraph`) |

No task is needed for the rest: `D-NOTIF-TEXT-IN-DUMP-IG` and `D-NOTIF-TIME-IN-DUMP-IG` are plan 11's parser rules;
`D-OPEN-CHAT-NOTIFIES-IG` = `no` is covered by every flow's `FINAL_READ`; with `D-MUTED-CHAT-NOTIFIES-IG` = `no` an
app-level mute counts as down (plan 11 Task 29), but a single chat muted inside Instagram is not detected — no muted-chat
check exists for Instagram (spec §7.5, D330): the runbook's set-up rule "hiçbir sohbeti sessize alma" (§3) replaces it,
and §6 check 5 tells the owner (Task 32, "deliberately not"); the `D-NOTIF-{…}-IG` kinds decide which notification cases
Task 20 records (`RECORD-CASES`).

- [ ] **Step 5: Commit**

```bash
git add v2/tools/experiments-gate v2/services/phone/test/setup/plan12-setup.spec.ts \
  && git commit -m "feat(v2-phone): add the Instagram experiment gate and a shared decision reader"
```

---

### Task 2: The Instagram driver data, its checks and the synthetic data

**Files:**
- Create: `v2/services/phone/src/domain/apps/instagram-family/ig-data.ts`, `v2/services/phone/src/domain/apps/instagram-family/ig-tree.ts`, `v2/services/phone/test/support/ig-synthetic.ts`
- Test: `v2/services/phone/src/domain/apps/instagram-family/ig-data.spec.ts`

**Interfaces:**
- Consumes: plan 11 Task 7 — `src/domain/apps/driver-data.ts`: `DriverData`, `driverDataProblems(d): string[]`, `REQUIRED_SELECTORS`; `src/domain/apps/thread-queue.ts`: `BubbleDelivery`; Task 2 — `src/domain/ui/ui-dump.ts`: `UiNode`, `UiTree`, `flattenTree`, `resolveChain`; `@jeeta/contracts`: `UiSelectorChain`, `MediaMarker`.
- Produces: `NodeSignature`, `IgDirectionRule`, `IgNotificationPattern`, `IgNotificationData`, `IgInboxData`, `IgData`, `IgDriverData`, `IG_TAP_SELECTORS`, `IG_READ_SELECTORS`, `igDriverDataProblems(d: IgDriverData): string[]`; `matchesSignature(n, s)`, `descendantsOf(n)`, `firstBelow(n, s)`, `nodeOf(tree, chain)`, `firstWith(tree, s)`, `labelOf(n)`, `normaliseUsername(v)`; test data `SYN_BUSINESS_PKG`, `SYN_PROBE_PKG`, `syn(name)`, `BUSINESS`, `PROBE`, `CUSTOMER_IG`, `SYN_SEND_CHAIN`, `SYN_BUSINESS_DATA`, `SYN_PROBE_DATA`.

The data the Instagram parsers and flows read, as plan 11's `DriverData` plus an `ig` block (C12-5). Nothing in it is
a selector: production instances are generated from recordings (Task 21). The synthetic instances use
`test.synthetic:id/…` ids, `SYN-` labels and hyphenated identities, so no real Instagram value is ever in a test.

- [ ] **Step 1: Write the failing test**

`v2/services/phone/test/support/ig-synthetic.ts` (test data the spec needs):

```ts
// v2/services/phone/test/support/ig-synthetic.ts — SYNTHETIC Instagram-family driver data for the tests of the generic
// parsers and flows. Every resource id is `test.synthetic:id/<name>` and every app label starts with `SYN-`: none of them is
// Instagram's (production data is generated from the recorded fixtures, Task 21). Synthetic identities use a hyphen,
// which Instagram usernames cannot contain, so they can never name a real account (spec §10.6).
import type { UiSelectorChain } from '@jeeta/contracts';
import type { IgDriverData, NodeSignature } from '../../src/domain/apps/instagram-family/ig-data';

export const SYN_BUSINESS_PKG = 'com.instagram.android';
export const SYN_PROBE_PKG = 'com.instagram.lite';
export const syn = (name: string): string => `test.synthetic:id/${name}`;
const byId = (name: string): UiSelectorChain => [{ strategy: 'resource-id', value: syn(name) }];
const sig = (name: string, className: string): NodeSignature => ({ resourceId: syn(name), className });

export const BUSINESS = { username: 'jeeta-fixture-business', displayName: 'Jeeta Fixture Business' } as const;
export const PROBE = { username: 'jeeta-fixture-probe', displayName: 'Jeeta Fixture Probe' } as const;
export const CUSTOMER_IG = { username: 'musteri-sentetik', displayName: 'Müşteri Sentetik' } as const;

/** The synthetic Send button — known only to the tests' own tap double (production: selectors.ts + send-tap.ts). */
export const SYN_SEND_CHAIN: UiSelectorChain = byId('send');

const common = (packageName: string): Omit<IgDriverData, 'ig' | 'selectors'> => ({
  packageName, versionName: '1.0.0-syn',
  screens: [
    { screenClass: 'MESSAGE_REQUEST', frameResourceIds: [syn('accept')], frameTexts: [] },
    { screenClass: 'PROFILE', frameResourceIds: [syn('profile_username')], frameTexts: [] },
    { screenClass: 'SETTINGS_SENSITIVE', frameResourceIds: [syn('settings_title')], frameTexts: [] },
    { screenClass: 'CHAT', frameResourceIds: [syn('compose')], frameTexts: [] },
    { screenClass: 'CHAT_LIST', frameResourceIds: [syn('inbox_list')], frameTexts: [] },
  ],
  dialogs: [],
  restrictionTexts: ['SYN-Try Again Later'],
  loggedOutNotificationTexts: ['SYN-You were logged out'],
  notOnWhatsAppTexts: [],
  messageListContainerIds: [syn('thread_list'), syn('inbox_list')],
  chatPaneResourceId: syn('thread_list'),
});

const igCommon = {
  bubbleText: { inbound: sig('bubble_text', 'android.widget.TextView'), outbound: sig('bubble_text', 'android.widget.TextView') },
  direction: { kind: 'row-signature' as const, inbound: sig('row_in', 'android.widget.LinearLayout'), outbound: sig('row_out', 'android.widget.LinearLayout') },
  statusLabels: { 'SYN-Sent': 'sent' as const, 'SYN-Seen': 'read' as const, 'SYN-Sending': 'clock' as const },
  composeEmptyTexts: ['SYN-Message...'],
  folders: [] as UiSelectorChain[],
};

/** The business app: inbox, header with the username, requests folder, accept control. */
export const SYN_BUSINESS_DATA: IgDriverData = {
  ...common(SYN_BUSINESS_PKG),
  selectors: {
    composeField: byId('compose'), messageList: byId('thread_list'), headerTitle: byId('header_title'), headerUsername: byId('header_username'),
    threadHeader: byId('header'), profileUsername: byId('profile_username'), directEntry: byId('direct'), requestsEntry: byId('requests_entry'),
    acceptButton: byId('accept'),
  },
  ig: {
    ...igCommon, role: 'BUSINESS', sentWhenNoPendingIndicator: false,
    inbox: { list: sig('inbox_list', 'androidx.recyclerview.widget.RecyclerView'), row: sig('row', 'android.view.ViewGroup'), title: sig('row_title', 'android.widget.TextView'), preview: sig('row_preview', 'android.widget.TextView'), time: sig('row_time', 'android.widget.TextView') },
    notification: { dmChannelIds: ['syn_dm'], requestChannelIds: ['syn_request'], keyField: 'shortcut', identityField: 'title', textPrefixedWithTitle: false,
      patterns: [{ kind: 'MEDIA', mediaKind: 'image', regex: '^SYN sent a photo\\.$' }, { kind: 'REACTION', mediaKind: null, regex: '^SYN reacted .+$' }] },
  },
};

/** The probe app: no inbox, no username in the header (identity from the profile), no "Sent" label. */
export const SYN_PROBE_DATA: IgDriverData = {
  ...common(SYN_PROBE_PKG),
  selectors: {
    composeField: byId('compose'), messageList: byId('thread_list'), headerTitle: byId('header_title'),
    threadHeader: byId('header'), profileUsername: byId('profile_username'),
  },
  ig: {
    ...igCommon, statusLabels: { 'SYN-Sending': 'clock' }, role: 'PROBE', sentWhenNoPendingIndicator: true, inbox: null,
    notification: { dmChannelIds: ['syn_dm'], requestChannelIds: [], keyField: 'shortcut', identityField: 'title', textPrefixedWithTitle: false, patterns: [] },
  },
};
```

`v2/services/phone/src/domain/apps/instagram-family/ig-data.spec.ts`:

```ts
// v2/services/phone/src/domain/apps/instagram-family/ig-data.spec.ts — synthetic data only (spec §10.6).
import { SYN_BUSINESS_DATA, SYN_PROBE_DATA } from '../../../../test/support/ig-synthetic';
import { igDriverDataProblems, type IgDriverData } from './ig-data';

describe('igDriverDataProblems (spec §7.5 "Seçiciler veri olarak tutulur")', () => {
  it('the synthetic business and probe data are complete', () => {
    expect(igDriverDataProblems(SYN_BUSINESS_DATA)).toEqual([]);
    expect(igDriverDataProblems(SYN_PROBE_DATA)).toEqual([]);
  });
  it('names every gap: no header, no identity proof, no inbox, the inbox outside the frame boundary, no DM channel, no send proof', () => {
    const broken: IgDriverData = {
      ...SYN_BUSINESS_DATA,
      selectors: { composeField: SYN_BUSINESS_DATA.selectors['composeField'] ?? [], messageList: SYN_BUSINESS_DATA.selectors['messageList'] ?? [] },
      messageListContainerIds: ['test.synthetic:id/thread_list'],
      ig: { ...SYN_BUSINESS_DATA.ig, statusLabels: { 'SYN-Sending': 'clock' }, notification: { ...SYN_BUSINESS_DATA.ig.notification, dmChannelIds: [], patterns: [{ kind: 'MEDIA', mediaKind: 'image', regex: '(' }] } },
    };
    expect(igDriverDataProblems(broken)).toEqual([
      'selectors.headerTitle missing',
      'no identity proof: neither headerUsername nor threadHeader + profileUsername',
      'ig.inbox.list is not a message-list container (its previews are customer text, C11-5)',
      'ig.notification.dmChannelIds empty',
      'no status label proves an outbound message reached the server',
      'ig.notification.patterns: invalid regex (',
    ]);
    expect(igDriverDataProblems({ ...SYN_BUSINESS_DATA, ig: { ...SYN_BUSINESS_DATA.ig, inbox: null, sentWhenNoPendingIndicator: true } }))
      .toEqual(['ig.inbox missing for a BUSINESS app', 'sentWhenNoPendingIndicator is allowed only for a PROBE app']);
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/domain/apps/instagram-family/ig-data.spec.ts`
Expected: FAIL — `Cannot find module './ig-data' from 'src/domain/apps/instagram-family/ig-data.spec.ts'`.

- [ ] **Step 3: Implement**

`v2/services/phone/src/domain/apps/instagram-family/ig-data.ts`:

```ts
// v2/services/phone/src/domain/apps/instagram-family/ig-data.ts — the driver data of the Instagram family (the business
// app com.instagram.android and the probe app com.instagram.lite): plan 11's DriverData plus what the Instagram parsers
// and flows read. Every value of a production instance is GENERATED from the recorded, sanitised fixtures under
// test/fixtures/<package>/<version>/ (plan 12 Task 21); nothing in this file is a selector. Pure.
import type { MediaMarker, UiSelectorChain } from '@jeeta/contracts';
import { driverDataProblems, type DriverData } from '../driver-data';
import type { BubbleDelivery } from '../thread-queue';

/** A kind of node inside a list: the same class and (when it has one) the same resource id. '' = the class alone. */
export interface NodeSignature { resourceId: string; className: string }

/** How a message row tells its direction (derived from the recorded inbound and outbound bubbles). */
export type IgDirectionRule =
  | { kind: 'text-signature' }                                                   // bubbleText.inbound ≠ .outbound
  | { kind: 'row-signature'; inbound: NodeSignature; outbound: NodeSignature }   // the rows differ
  | { kind: 'geometry' };                                                        // text centre left of the list centre = INBOUND

/** An app-generated notification text (a photo, a reaction, a call) recorded with its kind; `regex` is anchored. */
export interface IgNotificationPattern { kind: 'MEDIA' | 'REACTION' | 'CALL' | 'SYSTEM'; mediaKind: MediaMarker['kind'] | null; regex: string }

export interface IgNotificationData {
  /** Channels of direct-message notifications; a record on any other channel (likes, comments, follows) is ignored. */
  dmChannelIds: readonly string[];
  /** Channels that mark a message request (empty when the recording held none or it used a DM channel). */
  requestChannelIds: readonly string[];
  /** The record field that stays the same for one conversation (device experiment 2: D-NOTIF-STABLE-ID-IG). */
  keyField: 'shortcut' | 'tag' | 'key';
  /** The record field that holds the sender's username exactly, or null (the thread starts weak: WEAK_IDENTITY). */
  identityField: 'title' | 'conversationTitle' | 'sender' | null;
  /** The message text starts with "<title>: " in the record (stripped before it becomes an observation). */
  textPrefixedWithTitle: boolean;
  patterns: readonly IgNotificationPattern[];
}

export interface IgInboxData {
  list: NodeSignature;            // the direct-message list; its resource id is in messageListContainerIds (C11-5)
  row: NodeSignature;             // one conversation row: a direct child of the list
  title: NodeSignature;           // inside a row
  preview: NodeSignature;
  time: NodeSignature | null;
}

export interface IgData {
  role: 'BUSINESS' | 'PROBE';
  /** The text node of a message inside a row of the message list. */
  bubbleText: { inbound: NodeSignature; outbound: NodeSignature };
  direction: IgDirectionRule;
  /** Status labels shown under an outbound message (text or content description) → delivery (approved app text). */
  statusLabels: Readonly<Record<string, BubbleDelivery>>;
  /** What the empty compose field reports as its text (its hint), mapped to ''. */
  composeEmptyTexts: readonly string[];
  /** PROBE apps only: an outbound bubble with no pending or failed label counts as sent (the app shows no "Sent"). */
  sentWhenNoPendingIndicator: boolean;
  /** The direct-message inbox (BUSINESS only; the probe opens its one chat by ig.me). */
  inbox: IgInboxData | null;
  /** Inbox folders (tabs) tried in order after the default view; the requests folder is `selectors.requestsEntry`. */
  folders: readonly UiSelectorChain[];
  notification: IgNotificationData;
}

export interface IgDriverData extends DriverData { ig: IgData }

/** Taps a flow may make on an Instagram screen (all in `selectors`; the Send button is only in selectors.ts). */
export const IG_TAP_SELECTORS = ['threadHeader', 'directEntry', 'requestsEntry', 'acceptButton'] as const;
/** Reads: the conversation header and the profile's username. */
export const IG_READ_SELECTORS = ['headerTitle', 'headerUsername', 'profileUsername'] as const;

const has = (d: IgDriverData, name: string): boolean => (d.selectors[name]?.length ?? 0) > 0;

/** What is wrong with Instagram driver data, in a fixed order (an empty list = usable). */
export function igDriverDataProblems(d: IgDriverData): string[] {
  const p = [...driverDataProblems(d)];
  if (!has(d, 'headerTitle')) p.push('selectors.headerTitle missing');
  const canProve = has(d, 'headerUsername') || (has(d, 'threadHeader') && has(d, 'profileUsername'));
  if (!canProve) p.push('no identity proof: neither headerUsername nor threadHeader + profileUsername');
  if (d.ig.role === 'BUSINESS' && d.ig.inbox === null) p.push('ig.inbox missing for a BUSINESS app');
  if (d.ig.inbox !== null && !d.messageListContainerIds.includes(d.ig.inbox.list.resourceId)) {
    p.push('ig.inbox.list is not a message-list container (its previews are customer text, C11-5)');
  }
  if (d.ig.notification.dmChannelIds.length === 0) p.push('ig.notification.dmChannelIds empty');
  const confirms = Object.values(d.ig.statusLabels).some((v) => v === 'sent' || v === 'delivered' || v === 'read');
  if (!confirms && !d.ig.sentWhenNoPendingIndicator) p.push('no status label proves an outbound message reached the server');
  if (d.ig.sentWhenNoPendingIndicator && d.ig.role !== 'PROBE') p.push('sentWhenNoPendingIndicator is allowed only for a PROBE app');
  for (const pat of d.ig.notification.patterns) {
    try { new RegExp(pat.regex, 'u'); } catch { p.push(`ig.notification.patterns: invalid regex ${pat.regex}`); }
  }
  return p;
}
```

`v2/services/phone/src/domain/apps/instagram-family/ig-tree.ts`:

```ts
// v2/services/phone/src/domain/apps/instagram-family/ig-tree.ts — reading the UI tree with node signatures (pure).
import type { UiSelectorChain } from '@jeeta/contracts';
import { flattenTree, resolveChain, type UiNode, type UiTree } from '../../ui/ui-dump';
import type { NodeSignature } from './ig-data';

export const matchesSignature = (n: UiNode, s: NodeSignature): boolean =>
  n.className === s.className && (s.resourceId === '' || n.resourceId === s.resourceId);

/** Every node below `n` (not `n` itself), in document order. */
export function descendantsOf(n: UiNode): UiNode[] {
  const out: UiNode[] = [];
  const visit = (x: UiNode): void => { for (const c of x.children) { out.push(c); visit(c); } };
  visit(n);
  return out;
}

export const firstBelow = (n: UiNode, s: NodeSignature): UiNode | null => descendantsOf(n).find((d) => matchesSignature(d, s)) ?? null;

/** The node a chain resolves to on this tree, or null (NOT_FOUND and AMBIGUOUS alike: a read never guesses). */
export function nodeOf(tree: UiTree, chain: UiSelectorChain | undefined): UiNode | null {
  if (chain === undefined || chain.length === 0) return null;
  const r = resolveChain(tree, chain);
  return r.kind === 'found' ? r.node : null;
}

/** The first node of the tree with this signature (a list container: one per screen). */
export const firstWith = (tree: UiTree, s: NodeSignature): UiNode | null => flattenTree(tree).find((n) => matchesSignature(n, s)) ?? null;

/** The visible text of a node: its text, else its content description. */
export const labelOf = (n: UiNode): string => (n.text !== '' ? n.text : n.contentDesc);

/** "@Kaya.Ltd" → "kaya.ltd": usernames are stored lower-case without '@' (contracts §6.5(b) app_accounts.identityValue). */
export const normaliseUsername = (v: string): string => v.trim().replace(/^@/, '').toLowerCase();
```

- [ ] **Step 4: Run it and see it pass**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/domain/apps/instagram-family/ig-data.spec.ts && pnpm --filter @jeeta/phone exec tsc -p tsconfig.json --noEmit`
Expected: `Tests: 2 passed, 2 total`; the compilation exits 0.

- [ ] **Step 5: Commit**

```bash
git add v2/services/phone/src/domain/apps/instagram-family/ig-data.ts v2/services/phone/src/domain/apps/instagram-family/ig-tree.ts \
  v2/services/phone/src/domain/apps/instagram-family/ig-data.spec.ts v2/services/phone/test/support/ig-synthetic.ts \
  && git commit -m "feat(v2-phone): add the Instagram driver-data shape and its checks"
```

---

### Task 3: The simulated phone with the two Instagram apps

**Files:**
- Create: `v2/services/phone/test/support/ig-sim.ts`
- Test: `v2/services/phone/test/support/ig-sim.spec.ts`

**Interfaces:**
- Consumes: Task 2's synthetic data; plan 11 Task 2 `parseUiDump`, `flattenTree`, `nodeAtPath`, `resolveChain`; `@jeeta/contracts` ports `AdbPort`, `UiDriver`, `NotificationSource` (contracts §6.5(e)); `@jeeta/kernel` `Clock`, `ok`, `err`.
- Produces: `IgPeer`, `IgSimMessage`, `IgSimThread`, `IgScreen`, `class IgAppSim` (`screen`, `compose`, `restricted`, `sendMode: 'deliver' | 'clock' | 'drop'`, `typeFilter`, `visibleRows: number | null` (a full conversation screen that scrolls), `threads`, `rowPeers`, `thread(peer)`, `open(username)`, `render()`), `class IgPhoneSim` (`serial = 'emulator-5556'`, `business`, `probe`, `foreground`, `awake`, `versionName`, `appiumDown`, `delivered`, `adb: AdbPort`, `appium: UiDriver`, `notifications: NotificationSource`, `app(pkg)`, `current()`, `receive(app, from, text, { request? })`, `pageSource()`, `tapNode(n)`, `typeInto(n, text)`, `back()`, `openLink(pkg, url)`, `tapAt(x, y)`, `pollNow(families)`).

The flows, parsers, derivation and goal tests run against this simulation; the real apps are proven by the recorded
fixtures (Task 21), the device drill (Task 23) and the canary (Task 24). A Send in one app delivers to the other when
it is the other app's account, and an unread conversation is one notification record (channel `syn_dm`, or
`syn_request` while it is a request; shortcut `syn-th-<username>`; title = the username).

- [ ] **Step 1: Write the failing test**

`v2/services/phone/test/support/ig-sim.spec.ts`:

```ts
// v2/services/phone/test/support/ig-sim.spec.ts — the simulated Instagram phone behaves like the flows expect a phone to:
// a tap opens what it shows, Send delivers to the other app and posts its notification, a link opens the chat, and the
// raw-adb view is the same screen (synthetic data only, spec §10.6).
import { FakeClock } from '@jeeta/kernel';
import type { LeaseGuard } from '@jeeta/contracts';
import { flattenTree, parseUiDump } from '../../src/domain/ui/ui-dump';
import { BUSINESS, CUSTOMER_IG, PROBE, SYN_SEND_CHAIN, syn } from './ig-synthetic';
import { IgPhoneSim } from './ig-sim';

const guard: LeaseGuard = { token: 't:1', signal: new AbortController().signal, isCurrent: () => true };
const node = (sim: IgPhoneSim, id: string) => flattenTree(parseUiDump(sim.pageSource()) ?? { roots: [] }).find((n) => n.resourceId === syn(id));

describe('IgPhoneSim', () => {
  it('launch opens the feed; the direct control the inbox; a row its own conversation; BACK walks back out', () => {
    const sim = new IgPhoneSim(new FakeClock('2026-10-03T10:00:00.000Z'));
    sim.receive(sim.business, CUSTOMER_IG, 'Merhaba');
    sim.receive(sim.business, PROBE, 'Selam');
    void sim.adb.execOut({ serial: sim.serial, args: ['am', 'start', '-W', '-n', `${sim.business.pkg}/.Main`, '-p', sim.business.pkg], successMarker: 'Status: ok', timeoutMs: 100 }, guard);
    expect(sim.business.screen).toEqual({ kind: 'feed' });
    const direct = node(sim, 'direct');
    if (direct !== undefined) sim.tapNode(direct);
    expect(sim.business.screen).toEqual({ kind: 'inbox' });
    const rows = flattenTree(parseUiDump(sim.pageSource()) ?? { roots: [] }).filter((n) => n.resourceId === syn('row'));
    if (rows[1] !== undefined) sim.tapNode(rows[1]);
    expect(sim.business.screen).toEqual({ kind: 'thread', peer: PROBE.username });
    sim.back();
    expect(sim.business.screen).toEqual({ kind: 'inbox' });
  });

  it('Send delivers to the other app, which shows it in a notification until its chat is opened', async () => {
    const sim = new IgPhoneSim(new FakeClock('2026-10-03T10:00:00.000Z'));
    sim.openLink(sim.probe.pkg, `https://ig.me/m/${BUSINESS.username}`);
    expect(sim.foreground).toBe(sim.probe.pkg);
    await sim.appium.ensureSession(sim.serial);
    const compose = await sim.appium.find([{ strategy: 'resource-id', value: syn('compose') }], { timeoutMs: 10 });
    if (!compose.ok) throw new Error('no compose');
    await sim.appium.setText(compose.value, 'Merhaba işletme', guard);
    const send = await sim.appium.find(SYN_SEND_CHAIN, { timeoutMs: 10 });
    if (!send.ok) throw new Error('no send');
    await sim.appium.tap(send.value, guard);
    expect(sim.delivered).toEqual([{ from: PROBE.username, to: BUSINESS.username, text: 'Merhaba işletme' }]);
    const polled = await sim.notifications.poll(sim.serial, ['com.instagram'], 100);
    expect(polled.ok && polled.records.map((r) => [r.packageName, r.channelId, r.shortcutId, r.text])).toEqual([[sim.business.pkg, 'syn_dm', `syn-th-${PROBE.username}`, 'Merhaba işletme']]);
    sim.foreground = sim.business.pkg;
    sim.business.open(PROBE.username);
    const after = await sim.notifications.poll(sim.serial, ['com.instagram'], 100);
    expect(after.ok && after.records).toEqual([]);
  });

  it('the uiautomator dump over adb is the screen Appium sees', async () => {
    const sim = new IgPhoneSim(new FakeClock('2026-10-03T10:00:00.000Z'));
    sim.foreground = sim.business.pkg;
    await sim.appium.ensureSession(sim.serial);
    const r = await sim.adb.execOut({ serial: sim.serial, args: ['uiautomator', 'dump', '/dev/tty'], successMarker: 'UI hierchary dumped to', timeoutMs: 100 }, null);
    const src = await sim.appium.pageSource();
    expect(r.ok && src.ok && r.text.startsWith(src.value)).toBe(true);
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs test/support/ig-sim.spec.ts`
Expected: FAIL — `Cannot find module './ig-sim' from 'test/support/ig-sim.spec.ts'`.

- [ ] **Step 3: Implement**

`v2/services/phone/test/support/ig-sim.ts`:

```ts
// v2/services/phone/test/support/ig-sim.ts — a simulated phone with two Instagram-family apps (the business app and the
// probe app), rendering the SYNTHETIC screens of ig-synthetic.ts and answering the same adb argv and UiDriver calls the
// flows make. It stands in for the real apps in unit and application tests; the real apps are proven only by the
// recorded fixtures (Task 21), the device drill (Task 23) and the canary (Task 24). Synthetic data only (spec §10.6).
import { err, ok, type Clock, type Result } from '@jeeta/kernel';
import type {
  AdbCall, AdbDeviceEntry, AdbErrorCode, AdbPort, AdbResult, LeaseGuard, NotificationPollResult, NotificationRecord,
  NotificationSource, UiDriver, UiElementRef, UiError, UiSelectorChain,
} from '@jeeta/contracts';
import { flattenTree, nodeAtPath, parseUiDump, resolveChain, type UiNode } from '../../src/domain/ui/ui-dump';
import { BUSINESS, PROBE, SYN_BUSINESS_PKG, SYN_PROBE_PKG, syn } from './ig-synthetic';

export interface IgPeer { username: string; displayName: string }
/** `status`: the label under an outbound message ('SYN-Sent', 'SYN-Seen', 'SYN-Sending', or a label with a changing tail). */
export interface IgSimMessage { direction: 'INBOUND' | 'OUTBOUND'; text: string; status: string | null; timeMs: number }
export interface IgSimThread { peer: IgPeer; messages: IgSimMessage[]; request: boolean; unread: number; notificationId: number }
export type IgScreen = { kind: 'feed' } | { kind: 'inbox' } | { kind: 'requests' } | { kind: 'thread'; peer: string } | { kind: 'profile'; peer: string } | { kind: 'settings' };

const esc = (s: string): string => s.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;').replace(/\n/g, '&#10;');
interface N { id?: string; text?: string; desc?: string; cls?: string; click?: boolean; scroll?: boolean; b: [number, number, number, number]; kids?: N[] }
function xml(pkg: string, roots: N[]): string {
  const w = (n: N, i: number): string => {
    const a = `index="${i}" text="${esc(n.text ?? '')}" resource-id="${n.id === undefined ? '' : syn(n.id)}" class="${n.cls ?? 'android.widget.TextView'}" package="${pkg}" content-desc="${esc(n.desc ?? '')}" clickable="${String(n.click === true)}" scrollable="${String(n.scroll === true)}" enabled="true" bounds="[${n.b[0]},${n.b[1]}][${n.b[2]},${n.b[3]}]"`;
    return n.kids && n.kids.length > 0 ? `<node ${a}>${n.kids.map(w).join('')}</node>` : `<node ${a} />`;
  };
  return `<?xml version='1.0' encoding='UTF-8' standalone='yes' ?><hierarchy rotation="0">${roots.map(w).join('')}</hierarchy>`;
}

export class IgAppSim {
  screen: IgScreen = { kind: 'feed' };
  compose = '';
  restricted = false;
  sendMode: 'deliver' | 'clock' | 'drop' = 'deliver';
  /** Test knob: the app alters the text typed into the compose field (a field that cut or changed it). */
  typeFilter: ((t: string) => string) | null = null;
  /** Test knob: the conversation screen shows only the newest n messages (a full screen scrolls; null = all). */
  visibleRows: number | null = null;
  readonly threads = new Map<string, IgSimThread>();
  /** The peers of the inbox rows as last rendered, by row index (a tap opens the row's own conversation). */
  rowPeers: string[] = [];
  private nextNotification = 1;

  constructor(readonly pkg: string, readonly self: IgPeer, readonly opts: { usernameInHeader: boolean; sentLabel: boolean; inbox: boolean }) {}

  thread(peer: IgPeer): IgSimThread {
    const t = this.threads.get(peer.username) ?? { peer, messages: [], request: false, unread: 0, notificationId: this.nextNotification++ };
    this.threads.set(peer.username, t);
    return t;
  }
  open(peer: string): void {
    const t = this.threads.get(peer);
    if (t === undefined) return;
    t.unread = 0;                                        // opening the chat reads it and clears its notification
    this.screen = { kind: 'thread', peer };
  }

  render(): string {
    const frame = (kids: N[]): N => ({ cls: 'android.widget.FrameLayout', b: [0, 0, 1080, 2400], kids });
    if (this.restricted) return xml(this.pkg, [frame([{ id: 'banner', text: 'SYN-Try Again Later', b: [0, 100, 1080, 300] }])]);
    const s = this.screen;
    switch (s.kind) {
      case 'feed': return xml(this.pkg, [frame([{ id: 'feed_title', text: 'SYN-Feed', b: [0, 100, 800, 200] }, { id: 'direct', desc: 'SYN-direct', cls: 'android.widget.ImageView', click: true, b: [900, 100, 1080, 200] }])]);
      case 'settings': return xml(this.pkg, [frame([{ id: 'settings_title', text: 'SYN-Settings', b: [0, 100, 1080, 200] }, { id: 'linked', text: 'SYN-Accounts', click: true, b: [0, 300, 1080, 400] }])]);
      case 'inbox': case 'requests': {
        const shown = [...this.threads.values()].filter((t) => t.messages.length > 0 && t.request === (s.kind === 'requests'));
        this.rowPeers = shown.map((t) => t.peer.username);
        const rows: N[] = shown.map((t, i) => {
          const y = 300 + i * 160;
          const last = t.messages[t.messages.length - 1];
          return { id: 'row', cls: 'android.view.ViewGroup', click: true, b: [0, y, 1080, y + 160], kids: [
            { id: 'row_title', text: t.peer.displayName, b: [0, y, 800, y + 80] },
            { id: 'row_preview', text: last === undefined ? '' : (last.direction === 'OUTBOUND' ? `SYN-You: ${last.text}` : last.text).slice(0, 40), b: [0, y + 80, 800, y + 160] },
            { id: 'row_time', text: '1m', b: [800, y, 1080, y + 80] },
          ] };
        });
        const header: N[] = [{ id: 'inbox_title', text: s.kind === 'inbox' ? 'SYN-Inbox' : 'SYN-Requests', b: [0, 100, 800, 200] }];
        if (s.kind === 'inbox') header.push({ id: 'requests_entry', text: 'SYN-Requests', click: true, b: [800, 100, 1080, 200] });
        return xml(this.pkg, [frame([...header, { id: 'inbox_list', cls: 'androidx.recyclerview.widget.RecyclerView', scroll: true, b: [0, 300, 1080, 2400], kids: rows }])]);
      }
      case 'profile': {
        const t = this.threads.get(s.peer);
        return xml(this.pkg, [frame([{ id: 'profile_username', text: t?.peer.username ?? '', b: [0, 100, 1080, 200] }])]);
      }
      case 'thread': {
        const t = this.threads.get(s.peer);
        const head: N[] = [{ id: 'header_title', text: t?.peer.displayName ?? '', b: [100, 100, 900, 160] }];
        if (this.opts.usernameInHeader) head.push({ id: 'header_username', text: t?.peer.username ?? '', b: [100, 160, 900, 200] });
        let y = 300;
        const shown = t === undefined ? [] : this.visibleRows === null ? t.messages : t.messages.slice(-this.visibleRows);
        const rows: N[] = shown.map((m) => {
          const kids: N[] = [{ id: 'bubble_text', text: m.text, b: m.direction === 'INBOUND' ? [40, y, 600, y + 60] : [480, y, 1040, y + 60] }];
          const status = m.status === 'SYN-Sent' && !this.opts.sentLabel ? null : m.status;
          if (status !== null) kids.push({ id: 'status', text: status, b: [800, y + 60, 1040, y + 90] });
          const row: N = { id: m.direction === 'INBOUND' ? 'row_in' : 'row_out', cls: 'android.widget.LinearLayout', b: [0, y, 1080, y + 90], kids };
          y += 100;
          return row;
        });
        const bottom: N[] = t?.request === true
          ? [{ id: 'accept', text: 'SYN-Accept', cls: 'android.widget.Button', click: true, b: [0, 2200, 1080, 2300] }]
          : [{ id: 'compose', text: this.compose === '' ? 'SYN-Message...' : this.compose, cls: 'android.widget.EditText', click: true, b: [0, 2200, 900, 2300] },
            { id: 'send', desc: 'SYN-send', cls: 'android.widget.ImageView', click: true, b: [900, 2200, 1080, 2300] }];
        return xml(this.pkg, [frame([
          { id: 'header', cls: 'android.view.ViewGroup', click: true, b: [0, 100, 1080, 200], kids: head },
          { id: 'thread_list', cls: 'androidx.recyclerview.widget.RecyclerView', scroll: true, b: [0, 300, 1080, 2100], kids: rows },
          ...bottom,
        ])]);
      }
    }
  }
}

export class IgPhoneSim {
  readonly serial = 'emulator-5556';
  readonly business = new IgAppSim(SYN_BUSINESS_PKG, BUSINESS, { usernameInHeader: true, sentLabel: true, inbox: true });
  readonly probe = new IgAppSim(SYN_PROBE_PKG, PROBE, { usernameInHeader: false, sentLabel: false, inbox: false });
  /** 'home' or the package of the app on screen. */
  foreground: string = 'home';
  awake = true;
  versionName = '1.0.0-syn';
  appiumDown = false;
  readonly delivered: Array<{ from: string; to: string; text: string }> = [];
  readonly adb: AdbPort;
  readonly appium: UiDriver;
  readonly notifications: NotificationSource;

  constructor(private readonly clock: Clock) {
    this.adb = new IgSimAdb(this);
    this.appium = new IgSimAppium(this);
    this.notifications = { poll: (_s, families) => Promise.resolve(this.pollNow(families)) };
  }

  app(pkg: string): IgAppSim | null { return pkg === SYN_BUSINESS_PKG ? this.business : pkg === SYN_PROBE_PKG ? this.probe : null; }
  current(): IgAppSim | null { return this.foreground === 'home' ? null : this.app(this.foreground); }

  /** `from` writes to `app` (a customer, or the other app's account). */
  receive(app: IgAppSim, from: IgPeer, text: string, opts: { request?: boolean } = {}): void {
    const t = app.thread(from);
    if (opts.request === true) t.request = true;
    t.messages.push({ direction: 'INBOUND', text, status: null, timeMs: this.clock.wallNow().getTime() });
    const open = this.foreground === app.pkg && app.screen.kind === 'thread' && app.screen.peer === from.username;
    if (!open) t.unread++;
  }

  pageSource(): string {
    const app = this.current();
    if (app === null) return xml('com.android.launcher3', [{ cls: 'android.widget.FrameLayout', b: [0, 0, 1080, 2400] }]);
    return app.render();
  }

  // ── what a tap, a key, a link and Send do ─────────────────────────────────────────────────────
  tapNode(n: UiNode): boolean {
    const app = this.current();
    if (app === null) return false;
    const id = n.resourceId;
    if (id === syn('direct')) { app.screen = { kind: 'inbox' }; return true; }
    if (id === syn('requests_entry')) { app.screen = { kind: 'requests' }; return true; }
    if (id === syn('row')) {
      const peer = app.rowPeers[n.index];
      if (peer !== undefined) app.open(peer);
      return true;
    }
    if (id === syn('header') && app.screen.kind === 'thread') { app.screen = { kind: 'profile', peer: app.screen.peer }; return true; }
    if (id === syn('accept') && app.screen.kind === 'thread') { const t = app.threads.get(app.screen.peer); if (t) t.request = false; return true; }
    if (id === syn('send')) { this.send(app); return true; }
    return false;
  }
  typeInto(n: UiNode, text: string): void {
    const app = this.current();
    if (app !== null && n.resourceId === syn('compose')) app.compose = app.typeFilter ? app.typeFilter(text) : text;
  }
  back(): void {
    const app = this.current();
    if (app === null) return;
    const s = app.screen;
    if (s.kind === 'profile') app.screen = { kind: 'thread', peer: s.peer };
    else if (s.kind === 'thread') app.screen = { kind: app.threads.get(s.peer)?.request === true ? 'requests' : app.opts.inbox ? 'inbox' : 'feed' };
    else if (s.kind === 'requests') app.screen = { kind: 'inbox' };
    else if (s.kind === 'inbox' || s.kind === 'settings') app.screen = { kind: 'feed' };
    else this.foreground = 'home';
  }
  openLink(pkg: string, url: string): void {
    const app = this.app(pkg);
    if (app === null) return;
    this.foreground = app.pkg;
    const m = /^https:\/\/ig\.me\/m\/([^/?#]+)$/.exec(url);
    if (m === null || m[1] === undefined) { app.screen = { kind: 'feed' }; return; }
    const username = decodeURIComponent(m[1]);
    const known = [this.business.self, this.probe.self].find((p) => p.username === username) ?? app.threads.get(username)?.peer ?? { username, displayName: username };
    app.thread(known);
    app.open(username);
  }
  private send(app: IgAppSim): void {
    if (app.screen.kind !== 'thread' || app.compose === '' || app.sendMode === 'drop') return;
    const t = app.threads.get(app.screen.peer);
    if (t === undefined) return;
    const text = app.compose;
    t.messages.push({ direction: 'OUTBOUND', text, status: app.sendMode === 'clock' ? 'SYN-Sending' : 'SYN-Sent', timeMs: this.clock.wallNow().getTime() });
    app.compose = '';
    if (app.sendMode !== 'deliver') return;
    this.delivered.push({ from: app.self.username, to: t.peer.username, text });
    const other = [this.business, this.probe].find((a) => a !== app && a.self.username === t.peer.username);
    if (other !== undefined) this.receive(other, app.self, text);
  }
  tapAt(x: number, y: number): void {
    const tree = parseUiDump(this.pageSource());
    if (tree === null) return;
    const hits = flattenTree(tree).filter((n) => n.bounds !== null && x >= n.bounds.x && x < n.bounds.x + n.bounds.w && y >= n.bounds.y && y < n.bounds.y + n.bounds.h);
    for (let i = hits.length - 1; i >= 0; i--) { const n = hits[i]; if (n !== undefined && this.tapNode(n)) return; }
  }

  /** What the notification dump shows now: one record per conversation with unread messages. */
  pollNow(families: readonly string[]): NotificationPollResult {
    const records: NotificationRecord[] = [];
    for (const app of [this.business, this.probe]) {
      if (!families.some((f) => app.pkg.includes(f))) continue;
      for (const t of app.threads.values()) {
        if (t.unread === 0) continue;
        const inbound = t.messages.filter((m) => m.direction === 'INBOUND').slice(-Math.min(t.unread, 25));
        const last = inbound[inbound.length - 1];
        if (last === undefined) continue;
        records.push({
          key: `0|${app.pkg}|${t.notificationId}|null|10123`, packageName: app.pkg, userId: 0, postedAtMs: last.timeMs, whenMs: last.timeMs,
          channelId: t.request ? 'syn_request' : 'syn_dm', category: 'msg', isGroupSummary: false, isGroupConversation: false,
          shortcutId: `syn-th-${t.peer.username}`, tag: null, title: t.peer.username, conversationTitle: null, text: last.text,
          selfDisplayName: app.self.displayName, messages: inbound.map((m) => ({ text: m.text, timeMs: m.timeMs, sender: t.peer.username, senderKey: null })), extras: {},
        });
      }
    }
    return { ok: true, records, durationMs: 1 };
  }
}

class IgSimAppium implements UiDriver {
  readonly backend = 'appium' as const;
  private session = false;
  constructor(private readonly sim: IgPhoneSim) {}
  private dead(): Result<never, UiError> | null {
    if (this.sim.appiumDown) { const was = this.session; this.session = false; return err({ code: was ? 'SESSION_LOST' : 'BACKEND_DOWN', message: 'simulated Appium is down' }); }
    return this.session ? null : err({ code: 'BACKEND_DOWN', message: 'no session' });
  }
  ensureSession(): Promise<Result<void, UiError>> {
    if (this.sim.appiumDown) return Promise.resolve(err({ code: 'BACKEND_DOWN', message: 'connect ECONNREFUSED 127.0.0.1:4723' }));
    this.session = true;
    return Promise.resolve(ok(undefined));
  }
  endSession(): Promise<void> { this.session = false; return Promise.resolve(); }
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
  screenshotPng(): Promise<Result<Uint8Array, UiError>> {
    return Promise.resolve(this.dead() ?? ok(new Uint8Array([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 0])));
  }
}

const text = (t: string): AdbResult => ({ ok: true, stdout: new TextEncoder().encode(t), text: t, durationMs: 1 });
const fail = (code: AdbErrorCode, message: string): AdbResult => ({ ok: false, code, message, durationMs: 1 });

class IgSimAdb implements AdbPort {
  readonly calls: Array<readonly string[]> = [];
  constructor(private readonly sim: IgPhoneSim) {}
  serverVersion(): Promise<AdbResult> { return Promise.resolve(text('0029')); }
  listDevices(): Promise<{ ok: true; devices: AdbDeviceEntry[]; durationMs: number }> {
    return Promise.resolve({ ok: true, devices: [{ serial: this.sim.serial, state: 'device', model: 'sim' }], durationMs: 1 });
  }
  reconnect(): Promise<AdbResult> { return Promise.resolve(text('reconnecting')); }
  reboot(_s: string, _t: number, guard: LeaseGuard): Promise<AdbResult> { return Promise.resolve(guard.isCurrent() ? text('') : fail('LEASE_STALE', 'stale')); }
  forceStop(_s: string, _pkg: string, guard: LeaseGuard): Promise<AdbResult> { return Promise.resolve(guard.isCurrent() ? text('') : fail('LEASE_STALE', 'stale')); }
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
    if (a[0] === 'am' && a[1] === 'start') {
      const p = a.indexOf('-p');
      const pkg = p >= 0 ? (a[p + 1] ?? '') : '';
      const d = a.indexOf('-d');
      if (d >= 0) s.openLink(pkg, a[d + 1] ?? '');
      else { const app = s.app(pkg); if (app !== null) { s.foreground = app.pkg; app.screen = { kind: 'feed' }; } }
      return text('Starting: Intent\nStatus: ok\n');
    }
    if (a[0] === 'input' && a[1] === 'keyevent') {
      if (a[2] === 'KEYCODE_BACK') s.back(); else if (a[2] === 'KEYCODE_HOME') s.foreground = 'home'; else if (a[2] === 'KEYCODE_WAKEUP') s.awake = true;
      return text('');
    }
    if (a[0] === 'input' && a[1] === 'tap') { s.tapAt(Number(a[2]), Number(a[3])); return text(''); }
    if (cmd === 'uiautomator dump /dev/tty') return text(`${s.pageSource()}UI hierchary dumped to: /dev/tty\n`);
    if (cmd === 'dumpsys deviceidle') return text(`  mState=ACTIVE\n  mScreenOn=${String(s.awake)}\n`);
    if (a[0] === 'dumpsys' && a[1] === 'package') return text(`Packages:\n  Package [${a[2] ?? ''}] (1a2b3c):\n    versionCode=1 minSdk=26 targetSdk=34\n    versionName=${s.versionName}\n`);
    if (cmd === 'screencap -p') return { ok: true, stdout: new Uint8Array([0x89, 0x50, 0x4e, 0x47]), text: '', durationMs: 1 };
    if (cmd === 'ime reset' || a[0] === 'pidof' || (a[0] === 'am' && a[1] === 'force-stop')) return text('');
    return fail('SPAWN_FAILED', `the simulated phone has no answer for: ${cmd}`);
  }
}
```

- [ ] **Step 4: Run it and see it pass**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs test/support/ig-sim.spec.ts`
Expected: `Tests: 3 passed, 3 total`.

- [ ] **Step 5: Commit**

```bash
git add v2/services/phone/test/support/ig-sim.ts v2/services/phone/test/support/ig-sim.spec.ts \
  && git commit -m "test(v2-phone): add a simulated phone with the two Instagram apps"
```

---

### Task 4: The conversation screen parser

**Files:**
- Create: `v2/services/phone/src/domain/apps/instagram-family/thread-parser.ts`
- Test: `v2/services/phone/src/domain/apps/instagram-family/thread-parser.spec.ts`

**Interfaces:**
- Consumes: Task 2 (`IgDriverData`, `ig-tree.ts`), Task 3 (`IgPhoneSim`, `visibleRows`); plan 11 Task 8 `classifyScreen(pageSource, driver)`; plan 11 Task 7 `ThreadQueue`, `ThreadBubble`, `BubbleDelivery`; plan 11 Task 4 `normalizeObservedText`; Task 2 of plan 11 `parseUiDump`, `centreOf`.
- Produces: `parseIgThread(pageSource: string, data: IgDriverData): ThreadQueue | null`; `statusOf(data: IgDriverData, label: string): BubbleDelivery | undefined`.

Spec §7.5 "konuşma kuyruğu ayrıştırıcısı": bubbles in screen order with their direction (by the recorded direction
rule), the status label under our last outbound message (a recorded wording, also when a changing tail follows it:
"Seen" matches "Seen 2m"), the header's title and username, the compose field's text (its empty hint read as `''`),
and whether the screen is a message request. Instagram's times are relative ("2m"), so `day` and `minute` stay null and
plan 11's matching decides by text and position. The restriction wording inside the list is customer text (C11-5).
With no minute, `ordinalInMinute` is the bubble's occurrence among the identical bubbles (same direction and text)
above it on screen, not its screen index: the flow runner finds its anchor by direction, text and ordinal, and a full
chat scrolls by one when the reply arrives.

- [ ] **Step 1: Write the failing test**

`v2/services/phone/src/domain/apps/instagram-family/thread-parser.spec.ts`:

```ts
// v2/services/phone/src/domain/apps/instagram-family/thread-parser.spec.ts — synthetic screens (ig-sim) only (spec §10.6).
import { FakeClock } from '@jeeta/kernel';
import { classifyScreen } from '../../screens/classify-screen';
import { BUSINESS, CUSTOMER_IG, PROBE, SYN_BUSINESS_DATA, SYN_PROBE_DATA } from '../../../../test/support/ig-synthetic';
import { IgPhoneSim } from '../../../../test/support/ig-sim';
import type { IgDriverData } from './ig-data';
import { parseIgThread } from './thread-parser';

function sim() {
  const s = new IgPhoneSim(new FakeClock('2026-10-02T10:00:00.000Z'));
  s.foreground = s.business.pkg;
  return s;
}

describe('parseIgThread (spec §7.5 "konuşma kuyruğu ayrıştırıcısı")', () => {
  it('reads the bubbles in order with their direction, the status under our last message, the header identity and the compose text', () => {
    const s = sim();
    s.receive(s.business, CUSTOMER_IG, 'Merhaba');
    s.business.thread(CUSTOMER_IG).messages.push({ direction: 'OUTBOUND', text: 'Hoş geldiniz', status: 'SYN-Seen', timeMs: 0 });
    s.receive(s.business, CUSTOMER_IG, 'SYN-Try Again Later');
    s.business.open(CUSTOMER_IG.username);
    const q = parseIgThread(s.pageSource(), SYN_BUSINESS_DATA);
    expect(q).toMatchObject({ title: CUSTOMER_IG.displayName, identity: { kind: 'IG_USERNAME', value: CUSTOMER_IG.username }, isGroup: false, isMessageRequest: false, composeText: '' });
    expect(q?.bubbles.map((b) => [b.direction, b.text, b.delivery, b.ordinalInMinute, b.day, b.minute])).toEqual([
      ['INBOUND', 'Merhaba', null, 0, null, null], ['OUTBOUND', 'Hoş geldiniz', 'read', 0, null, null], ['INBOUND', 'SYN-Try Again Later', null, 0, null, null],
    ]);
    expect(classifyScreen(s.pageSource(), SYN_BUSINESS_DATA).screenClass).toBe('CHAT');
  });

  it('every direction rule gives the same directions: by row, by text node and by geometry', () => {
    const s = sim();
    s.receive(s.business, CUSTOMER_IG, 'bir');
    s.business.thread(CUSTOMER_IG).messages.push({ direction: 'OUTBOUND', text: 'iki', status: 'SYN-Sent', timeMs: 0 });
    s.business.open(CUSTOMER_IG.username);
    const geometry: IgDriverData = { ...SYN_BUSINESS_DATA, ig: { ...SYN_BUSINESS_DATA.ig, direction: { kind: 'geometry' } } };
    expect(parseIgThread(s.pageSource(), geometry)?.bubbles.map((b) => b.direction)).toEqual(['INBOUND', 'OUTBOUND']);
    const byText: IgDriverData = { ...SYN_BUSINESS_DATA, ig: { ...SYN_BUSINESS_DATA.ig, direction: { kind: 'text-signature' },
      bubbleText: { inbound: { resourceId: 'test.synthetic:id/nothing', className: 'android.widget.TextView' }, outbound: { resourceId: 'test.synthetic:id/bubble_text', className: 'android.widget.TextView' } } } };
    expect(parseIgThread(s.pageSource(), byText)?.bubbles.map((b) => [b.direction, b.text])).toEqual([['OUTBOUND', 'bir'], ['OUTBOUND', 'iki']]);
  });

  it('a pending message shows "clock"; the probe app (no "Sent" label) counts a settled bubble as sent; a request screen says so', () => {
    const s = sim();
    s.business.thread(CUSTOMER_IG).messages.push({ direction: 'OUTBOUND', text: 'bekliyor', status: 'SYN-Sending', timeMs: 0 });
    s.business.open(CUSTOMER_IG.username);
    expect(parseIgThread(s.pageSource(), SYN_BUSINESS_DATA)?.bubbles[0]?.delivery).toBe('clock');
    s.foreground = s.probe.pkg;
    s.probe.thread(BUSINESS).messages.push({ direction: 'OUTBOUND', text: 'PRB', status: 'SYN-Sent', timeMs: 0 });
    s.probe.open(BUSINESS.username);
    expect(parseIgThread(s.pageSource(), SYN_PROBE_DATA)).toMatchObject({ identity: null, title: BUSINESS.displayName, bubbles: [{ direction: 'OUTBOUND', delivery: 'sent' }] });
    s.foreground = s.business.pkg;
    s.receive(s.business, PROBE, 'yeni', { request: true });
    s.business.open(PROBE.username);
    expect(parseIgThread(s.pageSource(), SYN_BUSINESS_DATA)).toMatchObject({ isMessageRequest: true, composeText: null });
  });

  it('a status label with a changing tail ("SYN-Seen 2m") still counts; an unrecorded wording does not', () => {
    const s = sim();
    s.business.thread(CUSTOMER_IG).messages.push({ direction: 'OUTBOUND', text: 'bir', status: 'SYN-Seen 2m', timeMs: 0 });
    s.business.thread(CUSTOMER_IG).messages.push({ direction: 'OUTBOUND', text: 'iki', status: 'SYN-Seenish', timeMs: 0 });
    s.business.open(CUSTOMER_IG.username);
    expect(parseIgThread(s.pageSource(), SYN_BUSINESS_DATA)?.bubbles.map((b) => [b.text, b.delivery])).toEqual([['bir', 'read'], ['iki', null]]);
  });

  it('the ordinal counts identical bubbles only, so the last bubble keeps its ordinal when the oldest one scrolls off', () => {
    const s = sim();
    const t = s.business.thread(CUSTOMER_IG);
    for (const [direction, text] of [['INBOUND', 'Merhaba'], ['OUTBOUND', 'Selam'], ['INBOUND', 'Merhaba'], ['INBOUND', 'Fiyat?']] as const) {
      t.messages.push({ direction, text, status: null, timeMs: 0 });
    }
    s.business.open(CUSTOMER_IG.username);
    expect(parseIgThread(s.pageSource(), SYN_BUSINESS_DATA)?.bubbles.map((b) => [b.text, b.ordinalInMinute])).toEqual([['Merhaba', 0], ['Selam', 0], ['Merhaba', 1], ['Fiyat?', 0]]);
    s.business.visibleRows = 3;                                          // the oldest bubble scrolled off the top
    expect(parseIgThread(s.pageSource(), SYN_BUSINESS_DATA)?.bubbles.map((b) => [b.text, b.ordinalInMinute])).toEqual([['Selam', 0], ['Merhaba', 0], ['Fiyat?', 0]]);
  });

  it('is null when the screen has no message list (not a conversation) or is not a dump', () => {
    const s = sim();
    s.business.screen = { kind: 'inbox' };
    expect(parseIgThread(s.pageSource(), SYN_BUSINESS_DATA)).toBeNull();
    expect(parseIgThread('ERROR: could not get idle state.', SYN_BUSINESS_DATA)).toBeNull();
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/domain/apps/instagram-family/thread-parser.spec.ts`
Expected: FAIL — `Cannot find module './thread-parser'`.

- [ ] **Step 3: Implement**

`v2/services/phone/src/domain/apps/instagram-family/thread-parser.ts`:

```ts
// v2/services/phone/src/domain/apps/instagram-family/thread-parser.ts — an Instagram conversation screen → ThreadQueue
// (spec §7.5 "konuşma kuyruğu ayrıştırıcısı"). Pure. Screen times are not read: Instagram labels them relatively
// ("Today", "2m"), which needs a clock, and plan 11's matching treats a missing minute as compatible (it then decides
// by text and the place after the anchor).
import { normalizeObservedText } from '../../observations/text';
import { classifyScreen } from '../../screens/classify-screen';
import { centreOf, parseUiDump, type UiNode } from '../../ui/ui-dump';
import type { BubbleDelivery, ThreadBubble, ThreadQueue } from '../thread-queue';
import type { IgDriverData } from './ig-data';
import { descendantsOf, labelOf, matchesSignature, nodeOf, normaliseUsername } from './ig-tree';

type Direction = 'INBOUND' | 'OUTBOUND';

function directionOf(data: IgDriverData, list: UiNode, row: UiNode, text: UiNode): Direction | null {
  const rule = data.ig.direction;
  switch (rule.kind) {
    case 'text-signature':
      if (matchesSignature(text, data.ig.bubbleText.inbound)) return 'INBOUND';
      return matchesSignature(text, data.ig.bubbleText.outbound) ? 'OUTBOUND' : null;
    case 'row-signature':
      if (matchesSignature(row, rule.inbound)) return 'INBOUND';
      return matchesSignature(row, rule.outbound) ? 'OUTBOUND' : null;
    case 'geometry': {
      if (text.bounds === null || list.bounds === null) return null;
      return centreOf(text.bounds).x < centreOf(list.bounds).x ? 'INBOUND' : 'OUTBOUND';
    }
  }
}

/** A status label: the recorded wording itself, or the recorded wording followed by a space and a part that changes
 *  ("Seen" also matches "Seen 2m ago"); the longest recorded wording wins. */
export function statusOf(data: IgDriverData, label: string): BubbleDelivery | undefined {
  const exact = data.ig.statusLabels[label];
  if (exact !== undefined) return exact;
  const key = Object.keys(data.ig.statusLabels).filter((k) => label.startsWith(`${k} `)).sort((a, b) => b.length - a.length)[0];
  return key === undefined ? undefined : data.ig.statusLabels[key];
}

const isBubbleText = (data: IgDriverData, n: UiNode): boolean =>
  matchesSignature(n, data.ig.bubbleText.inbound) || matchesSignature(n, data.ig.bubbleText.outbound);

export function parseIgThread(pageSource: string, data: IgDriverData): ThreadQueue | null {
  const tree = parseUiDump(pageSource);
  if (tree === null) return null;
  const list = nodeOf(tree, data.selectors['messageList']);
  if (list === null) return null;
  const bubbles: ThreadBubble[] = [];
  for (const row of list.children) {
    for (const n of [row, ...descendantsOf(row)]) {
      const label = labelOf(n);
      const status = statusOf(data, label);
      if (status !== undefined && !isBubbleText(data, n)) {
        const lastOut = [...bubbles].reverse().find((b) => b.direction === 'OUTBOUND');
        if (lastOut !== undefined) lastOut.delivery = status;
        continue;
      }
      if (!isBubbleText(data, n) || n.text === '') continue;
      const direction = directionOf(data, list, row, n);
      if (direction === null) continue;
      // No minute is shown, so the ordinal counts only the identical bubbles above it on screen (same direction and
      // text): the runner's screen anchor (plan 11 belowAnchor) then survives a full chat scrolling by one when our
      // reply arrives — a plain screen index would shift and every reply in a full chat would end UNCONFIRMED.
      const norm = normalizeObservedText(n.text);
      const ordinal = bubbles.filter((b) => b.direction === direction && normalizeObservedText(b.text) === norm).length;
      bubbles.push({
        direction, kind: 'TEXT', mediaKind: null, text: n.text, textTruncated: false,
        day: null, minute: null, ordinalInMinute: ordinal, delivery: null, senderLabel: null,
      });
    }
  }
  if (data.ig.sentWhenNoPendingIndicator) {
    for (const b of bubbles) if (b.direction === 'OUTBOUND' && b.delivery === null) b.delivery = 'sent';
  }
  const titleNode = nodeOf(tree, data.selectors['headerTitle']);
  const userNode = nodeOf(tree, data.selectors['headerUsername']);
  const username = userNode === null ? '' : normaliseUsername(labelOf(userNode));
  const compose = nodeOf(tree, data.selectors['composeField']);
  const composeText = compose === null ? null : data.ig.composeEmptyTexts.includes(compose.text) ? '' : compose.text;
  return {
    title: titleNode === null ? null : labelOf(titleNode),
    identity: username === '' ? null : { kind: 'IG_USERNAME', value: username },
    isGroup: false,
    isMessageRequest: classifyScreen(pageSource, data).screenClass === 'MESSAGE_REQUEST',
    bubbles,
    composeText,
  };
}
```

- [ ] **Step 4: Run it and see it pass**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/domain/apps/instagram-family/thread-parser.spec.ts`
Expected: `Tests: 6 passed, 6 total`.

- [ ] **Step 5: Commit**

```bash
git add v2/services/phone/src/domain/apps/instagram-family/thread-parser.ts v2/services/phone/src/domain/apps/instagram-family/thread-parser.spec.ts \
  && git commit -m "feat(v2-phone): parse the Instagram conversation screen"
```

---

### Task 5: The inbox parser and the row choice (Review Focus 1, 2)

**Files:**
- Create: `v2/services/phone/src/domain/apps/instagram-family/inbox-parser.ts`
- Test: `v2/services/phone/src/domain/apps/instagram-family/inbox-parser.spec.ts`

**Interfaces:**
- Consumes: Task 2, Task 3; plan 11 Task 4 `normalizeObservedText(text)`; plan 11 Task 7 `ChatListRow`.
- Produces: `parseIgInbox(pageSource, data): ChatListRow[] | null` (`conversationKey: null`, `handle` = the row's structural path); `previewMatches(previewText, text): boolean`; `interface RowTarget { title; username; lastInboundText; requirePreview }`; `type RowPick = { kind: 'row'; row } | { kind: 'none' } | { kind: 'ambiguous'; count }`; `pickInboxRow(rows, target): RowPick`; `titleIsUnique(rows, title): boolean`.

Instagram's inbox shows no conversation id: a row is chosen by its title (the thread's title or username), the
preview breaks a tie, a weak thread (no username) needs the preview too, and a strong thread whose title fits no row
(the notification titled it by username, the row shows the display name) is found by its newest inbound text alone —
safe because the runner's `VERIFY_RECIPIENT` proves the header's username before anything is typed. More than one
fitting row is `ambiguous`: never a guess.

- [ ] **Step 1: Write the failing test**

`v2/services/phone/src/domain/apps/instagram-family/inbox-parser.spec.ts`:

```ts
// v2/services/phone/src/domain/apps/instagram-family/inbox-parser.spec.ts — synthetic screens (ig-sim) only (spec §10.6).
import { FakeClock } from '@jeeta/kernel';
import { classifyScreen } from '../../screens/classify-screen';
import { CUSTOMER_IG, PROBE, SYN_BUSINESS_DATA } from '../../../../test/support/ig-synthetic';
import { IgPhoneSim } from '../../../../test/support/ig-sim';
import { parseIgInbox, pickInboxRow, previewMatches, titleIsUnique } from './inbox-parser';

describe('parseIgInbox and pickInboxRow (spec §7.5: the reply goes into the chat opened from the inbox row)', () => {
  const s = new IgPhoneSim(new FakeClock('2026-10-02T10:00:00.000Z'));
  s.foreground = s.business.pkg;
  s.receive(s.business, CUSTOMER_IG, 'Siparişim nerede, bugün gelir mi acaba?');
  s.receive(s.business, PROBE, 'SYN-Try Again Later');
  s.receive(s.business, { username: 'ikinci-musteri', displayName: CUSTOMER_IG.displayName }, 'Başka bir mesaj');
  s.business.screen = { kind: 'inbox' };
  const rows = parseIgInbox(s.pageSource(), SYN_BUSINESS_DATA) ?? [];

  it('reads every row: title, preview, time, the structural handle; no conversation key on screen', () => {
    expect(rows.map((r) => [r.title, r.previewText, r.timeLabel, r.conversationKey])).toEqual([
      [CUSTOMER_IG.displayName, 'Siparişim nerede, bugün gelir mi acaba?', '1m', null],
      [PROBE.displayName, 'SYN-Try Again Later', '1m', null],
      [CUSTOMER_IG.displayName, 'Başka bir mesaj', '1m', null],
    ]);
    expect(rows[0]?.handle).toMatch(/^0\/\d+\/0$/);
  });

  it('a restriction text in a preview is customer text: the screen stays CHAT_LIST (C11-5)', () => {
    expect(classifyScreen(s.pageSource(), SYN_BUSINESS_DATA).screenClass).toBe('CHAT_LIST');
  });

  it('picks by title or username; two rows with one title fall to the preview; a weak thread needs the preview; never a guess', () => {
    expect(pickInboxRow(rows, { title: PROBE.displayName, username: null, lastInboundText: null, requirePreview: false })).toMatchObject({ kind: 'row', row: { title: PROBE.displayName } });
    expect(pickInboxRow(rows, { title: CUSTOMER_IG.displayName, username: null, lastInboundText: null, requirePreview: false })).toEqual({ kind: 'ambiguous', count: 2 });
    expect(pickInboxRow(rows, { title: CUSTOMER_IG.displayName, username: null, lastInboundText: 'Başka bir mesaj', requirePreview: false }))
      .toMatchObject({ kind: 'row', row: { previewText: 'Başka bir mesaj' } });
    expect(pickInboxRow(rows, { title: PROBE.displayName, username: null, lastInboundText: null, requirePreview: true })).toEqual({ kind: 'none' });
    expect(pickInboxRow(rows, { title: null, username: 'Nobody', lastInboundText: null, requirePreview: false })).toEqual({ kind: 'none' });
    expect(titleIsUnique(rows, CUSTOMER_IG.displayName)).toBe(false);
    expect(titleIsUnique(rows, PROBE.displayName)).toBe(true);
  });

  it('a strong thread titled by its username finds its row by the newest inbound text; a weak one never does', () => {
    const byText = { title: CUSTOMER_IG.username, username: CUSTOMER_IG.username, lastInboundText: 'Siparişim nerede, bugün gelir mi acaba?', requirePreview: false };
    expect(pickInboxRow(rows, byText)).toMatchObject({ kind: 'row', row: { previewText: 'Siparişim nerede, bugün gelir mi acaba?' } });
    expect(pickInboxRow(rows, { ...byText, lastInboundText: 'Bambaşka' })).toEqual({ kind: 'none' });
    expect(pickInboxRow(rows, { ...byText, username: null, requirePreview: true })).toEqual({ kind: 'none' });
  });

  it('a cut preview matches the start of the full text; another text does not', () => {
    expect(previewMatches('Siparişim nerede, bugün\u2026', 'Siparişim nerede, bugün gelir mi acaba?')).toBe(true);
    expect(previewMatches('Siparişim nerede...', 'Siparişim nerede, bugün gelir mi acaba?')).toBe(true);
    expect(previewMatches('Merhaba', 'Siparişim nerede')).toBe(false);
    expect(previewMatches('', 'x')).toBe(false);
  });

  it('is null without inbox data or on a screen without the inbox list', () => {
    expect(parseIgInbox(s.pageSource(), { ...SYN_BUSINESS_DATA, ig: { ...SYN_BUSINESS_DATA.ig, inbox: null } })).toBeNull();
    s.business.screen = { kind: 'feed' };
    expect(parseIgInbox(s.pageSource(), SYN_BUSINESS_DATA)).toBeNull();
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/domain/apps/instagram-family/inbox-parser.spec.ts`
Expected: FAIL — `Cannot find module './inbox-parser'`.

- [ ] **Step 3: Implement**

`v2/services/phone/src/domain/apps/instagram-family/inbox-parser.ts`:

```ts
// v2/services/phone/src/domain/apps/instagram-family/inbox-parser.ts — the direct-message inbox → ChatListRow[], and
// the rule that picks the row a reply or a read opens (spec §7.5 "Instagram yanıtı, gelen mesajı taşıyan gelen kutusu
// satırından açılan sohbete yazılır"; a display name is never proof — the opened chat's header is, see the flows). Pure.
import { normalizeObservedText } from '../../observations/text';
import { parseUiDump } from '../../ui/ui-dump';
import type { ChatListRow } from '../thread-queue';
import type { IgDriverData } from './ig-data';
import { firstBelow, firstWith, labelOf, matchesSignature, normaliseUsername } from './ig-tree';

/** Instagram rows carry no conversation id on screen: conversationKey is null and `handle` is the row's structural path. */
export function parseIgInbox(pageSource: string, data: IgDriverData): ChatListRow[] | null {
  const inbox = data.ig.inbox;
  if (inbox === null) return null;
  const tree = parseUiDump(pageSource);
  if (tree === null) return null;
  const list = firstWith(tree, inbox.list);
  if (list === null) return null;
  return list.children.filter((row) => matchesSignature(row, inbox.row)).map((row) => {
    const title = firstBelow(row, inbox.title);
    const preview = firstBelow(row, inbox.preview);
    const time = inbox.time === null ? null : firstBelow(row, inbox.time);
    return {
      conversationKey: null, title: title === null ? '' : labelOf(title), previewText: preview === null ? '' : labelOf(preview),
      timeLabel: time === null ? '' : labelOf(time), isGroup: false, handle: row.path,
    };
  });
}

const ELLIPSIS_RE = /(?:\u2026|\.\.\.)$/u;

/** The row's preview is the start of `text` (previews are cut and may end in an ellipsis). */
export function previewMatches(previewText: string, text: string): boolean {
  const p = normalizeObservedText(previewText.replace(ELLIPSIS_RE, ''));
  const t = normalizeObservedText(text);
  return p.length > 0 && t.startsWith(p);
}

export interface RowTarget {
  /** The thread's last notification title (often the display name). */
  title: string | null;
  /** The strong identity, when known. */
  username: string | null;
  /** The newest inbound text of the thread, when known. */
  lastInboundText: string | null;
  /** A weak thread (no username yet): the preview must also match, so a same-named stranger is never taken. */
  requirePreview: boolean;
}
export type RowPick = { kind: 'row'; row: ChatListRow } | { kind: 'none' } | { kind: 'ambiguous'; count: number };

/** Rows whose title is the thread's title or its username; more than one → the preview decides; still more → ambiguous.
 *  A strong thread (username known) whose title fits no row — the notification titled it by username, the inbox shows
 *  the display name — is found by its newest inbound text alone: the runner's VERIFY_RECIPIENT proves the header's
 *  username before anything is typed, so a wrong row can only fail, never send. */
export function pickInboxRow(rows: readonly ChatListRow[], t: RowTarget): RowPick {
  const user = t.username === null ? null : normaliseUsername(t.username);
  let hits = rows.filter((r) => !r.isGroup && ((t.title !== null && r.title === t.title) || (user !== null && normaliseUsername(r.title) === user)));
  const text0 = t.lastInboundText;
  if (hits.length === 0 && !t.requirePreview && user !== null && text0 !== null) hits = rows.filter((r) => !r.isGroup && previewMatches(r.previewText, text0));
  if (t.requirePreview || hits.length > 1) {
    const text = t.lastInboundText;
    hits = text === null ? (t.requirePreview ? [] : hits) : hits.filter((r) => previewMatches(r.previewText, text));
  }
  if (hits.length === 1 && hits[0] !== undefined) return { kind: 'row', row: hits[0] };
  return hits.length === 0 ? { kind: 'none' } : { kind: 'ambiguous', count: hits.length };
}

/** Rows that share a title on this screen (a weak thread is never upgraded from such a row). */
export const titleIsUnique = (rows: readonly ChatListRow[], title: string): boolean => rows.filter((r) => r.title === title).length === 1;
```

- [ ] **Step 4: Run it and see it pass**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/domain/apps/instagram-family/inbox-parser.spec.ts`
Expected: `Tests: 6 passed, 6 total`.

- [ ] **Step 5: Commit**

```bash
git add v2/services/phone/src/domain/apps/instagram-family/inbox-parser.ts v2/services/phone/src/domain/apps/instagram-family/inbox-parser.spec.ts \
  && git commit -m "feat(v2-phone): parse the Instagram inbox and choose a row without guessing"
```

---

### Task 6: Notification rules and text fidelity

**Files:**
- Create: `v2/services/phone/src/domain/apps/instagram-family/notification.ts`
- Test: `v2/services/phone/src/domain/apps/instagram-family/notification.spec.ts`

**Interfaces:**
- Consumes: Task 2; plan 11 Task 6 `RecordMessage` (`src/domain/notifications/candidates.ts`); `@jeeta/contracts` `NotificationRecord`, `PHONE_LIMITS.notificationTextLimit` (1,024), `ThreadKeySource`, `ObservationKind`, `MediaMarker`, `ContactAddress`.
- Produces: `IgThreadKey` and `IgMessageShape` (structurally plan 11's `ThreadKeyInfo` and `MessageShape`); `igThreadKeyOf(record, data): IgThreadKey | 'ignore' | null`; `classifyIgMessage(message, record, data): IgMessageShape`; `isIgLoggedOutNotice(record, data): boolean`; `igCannotReproduce(text, { refuseNewlines }): boolean`.

A record on a channel that is neither a recorded DM channel nor a request channel (likes, comments, follows) is
`'ignore'`; a DM record without the recorded key field is `null` (plan 11's C11-9 weak path). The key becomes
`ig:<value>` (`NOTIFICATION_SHORTCUT` for the shortcut, else `NOTIFICATION_CONVERSATION_ID`); the identity is read from
the recorded field, never for a group. Recorded app-generated texts (a photo, a reaction, a call, a voice note) become
their kind, never `TEXT` customer text. Text fidelity (acceptance gate 9) refuses what the compose field cannot hold
exactly; a line feed only under Task 30.

- [ ] **Step 1: Write the failing test**

`v2/services/phone/src/domain/apps/instagram-family/notification.spec.ts`:

```ts
// v2/services/phone/src/domain/apps/instagram-family/notification.spec.ts — synthetic records only (spec §10.6).
import type { NotificationRecord } from '@jeeta/contracts';
import { messagesOf } from '../../notifications/candidates';
import { SYN_BUSINESS_DATA } from '../../../../test/support/ig-synthetic';
import type { IgDriverData } from './ig-data';
import { classifyIgMessage, igCannotReproduce, igThreadKeyOf, isIgLoggedOutNotice } from './notification';

const rec = (over: Partial<NotificationRecord> = {}): NotificationRecord => ({
  key: '0|com.instagram.android|7|null|10123', packageName: 'com.instagram.android', userId: 0, postedAtMs: 1, whenMs: 1, channelId: 'syn_dm',
  category: 'msg', isGroupSummary: false, isGroupConversation: false, shortcutId: 'syn-th-musteri-sentetik', tag: 'syn-tag', title: '@Musteri-Sentetik',
  conversationTitle: null, text: 'Merhaba', selfDisplayName: 'Jeeta Fixture Business',
  messages: [{ text: 'Merhaba', timeMs: 1, sender: '@Musteri-Sentetik', senderKey: null }], extras: {}, ...over,
});
const withNotif = (n: Partial<IgDriverData['ig']['notification']>): IgDriverData => ({ ...SYN_BUSINESS_DATA, ig: { ...SYN_BUSINESS_DATA.ig, notification: { ...SYN_BUSINESS_DATA.ig.notification, ...n } } });

describe('igThreadKeyOf (spec §7.5 "kararlı bir konuşma anahtarı"; never a display name alone)', () => {
  it('keys a direct message by the recorded stable field and takes the username from the recorded identity field', () => {
    expect(igThreadKeyOf(rec(), SYN_BUSINESS_DATA)).toEqual({
      conversationKey: 'ig:syn-th-musteri-sentetik', keySource: 'NOTIFICATION_SHORTCUT', identity: { kind: 'IG_USERNAME', value: 'musteri-sentetik' },
      title: '@Musteri-Sentetik', isGroup: false, isMessageRequest: false,
    });
    expect(igThreadKeyOf(rec(), withNotif({ keyField: 'tag', identityField: null }))).toMatchObject({ conversationKey: 'ig:syn-tag', keySource: 'NOTIFICATION_CONVERSATION_ID', identity: null });
    expect(igThreadKeyOf(rec(), withNotif({ keyField: 'key', identityField: 'sender' }))).toMatchObject({ conversationKey: 'ig:0|com.instagram.android|7|null|10123', identity: { value: 'musteri-sentetik' } });
  });
  it('a like, a comment or a follow (another channel) is ignored; a request channel marks a request; no stable key is null (C11-9)', () => {
    expect(igThreadKeyOf(rec({ channelId: 'syn_likes' }), SYN_BUSINESS_DATA)).toBe('ignore');
    expect(igThreadKeyOf(rec({ channelId: null }), SYN_BUSINESS_DATA)).toBe('ignore');
    expect(igThreadKeyOf(rec({ channelId: 'syn_request' }), SYN_BUSINESS_DATA)).toMatchObject({ isMessageRequest: true });
    expect(igThreadKeyOf(rec({ shortcutId: null }), SYN_BUSINESS_DATA)).toBeNull();
  });
  it('a group conversation is a group with no personal identity (spec §7.5: never automated)', () => {
    expect(igThreadKeyOf(rec({ isGroupConversation: true, conversationTitle: 'Grup' }), SYN_BUSINESS_DATA)).toMatchObject({ isGroup: true, identity: null, title: 'Grup' });
  });
});

describe('classifyIgMessage (spec §7.5 "Gözlem türü")', () => {
  it('text is TEXT; a recorded photo text is MEDIA without caption; a reaction is REACTION; our own is OUTBOUND', () => {
    const r = rec();
    expect(classifyIgMessage(messagesOf(r)[0]!, r, SYN_BUSINESS_DATA)).toEqual({ direction: 'INBOUND', kind: 'TEXT', media: null, targetText: null, text: 'Merhaba', textTruncated: false });
    const photo = rec({ messages: [{ text: 'SYN sent a photo.', timeMs: 1, sender: 'x', senderKey: null }] });
    expect(classifyIgMessage(messagesOf(photo)[0]!, photo, SYN_BUSINESS_DATA)).toMatchObject({ kind: 'MEDIA', media: { kind: 'image', caption: null } });
    const like = rec({ messages: [{ text: 'SYN reacted ❤️ to your message', timeMs: 1, sender: 'x', senderKey: null }] });
    expect(classifyIgMessage(messagesOf(like)[0]!, like, SYN_BUSINESS_DATA)).toMatchObject({ kind: 'REACTION', media: null });
    const own = rec({ messages: [{ text: 'Biz', timeMs: 1, sender: null, senderKey: null }] });
    expect(classifyIgMessage(messagesOf(own)[0]!, own, SYN_BUSINESS_DATA)).toMatchObject({ direction: 'OUTBOUND', kind: 'TEXT' });
  });
  it('strips a recorded "<title>: " prefix, and marks a text of exactly 1,024 characters as possibly cut', () => {
    const r = rec({ messages: [{ text: '@Musteri-Sentetik: Merhaba: nasılsınız', timeMs: 1, sender: 'x', senderKey: null }] });
    expect(classifyIgMessage(messagesOf(r)[0]!, r, withNotif({ textPrefixedWithTitle: true })).text).toBe('Merhaba: nasılsınız');
    const long = rec({ messages: [{ text: 'a'.repeat(1_024), timeMs: 1, sender: 'x', senderKey: null }] });
    expect(classifyIgMessage(messagesOf(long)[0]!, long, SYN_BUSINESS_DATA).textTruncated).toBe(true);
  });
  it('the passive logout notice is the recorded text in the title or text', () => {
    expect(isIgLoggedOutNotice(rec({ title: 'SYN-You were logged out' }), SYN_BUSINESS_DATA)).toBe(true);
    expect(isIgLoggedOutNotice(rec(), SYN_BUSINESS_DATA)).toBe(false);
  });
});

describe('igCannotReproduce (spec §7.5 "Metin sadakati": refused, never changed)', () => {
  it('Turkish, emoji, shell metacharacters and line breaks are reproducible; control characters and lone surrogates are not', () => {
    expect(igCannotReproduce("Merhaba Ayşe; 'tırnak' $(id) & \"x\"\nikinci satır 😀\ttab", { refuseNewlines: false })).toBe(false);
    expect(igCannotReproduce('a\u0000b', { refuseNewlines: false })).toBe(true);
    expect(igCannotReproduce('a\rb', { refuseNewlines: false })).toBe(true);
    expect(igCannotReproduce('a\ud800b', { refuseNewlines: false })).toBe(true);
    expect(igCannotReproduce('a\nb', { refuseNewlines: true })).toBe(true);
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/domain/apps/instagram-family/notification.spec.ts`
Expected: FAIL — `Cannot find module './notification'`.

- [ ] **Step 3: Implement**

`v2/services/phone/src/domain/apps/instagram-family/notification.ts`:

```ts
// v2/services/phone/src/domain/apps/instagram-family/notification.ts — Instagram notification records → thread key and
// message shape (spec §7.5 "Gelen mesaj", "Gözlem türü"), and the app path's text fidelity (spec §7.5 "Metin sadakati").
// Pure. The shapes equal plan 11's ThreadKeyInfo and MessageShape structurally (the domain cannot import application).
import { PHONE_LIMITS, type ContactAddress, type MediaMarker, type NotificationRecord, type ObservationKind, type ThreadKeySource } from '@jeeta/contracts';
import type { RecordMessage } from '../../notifications/candidates';
import type { IgDriverData } from './ig-data';
import { normaliseUsername } from './ig-tree';

export interface IgThreadKey {
  conversationKey: string; keySource: ThreadKeySource; identity: ContactAddress | null;
  title: string | null; isGroup: boolean; isMessageRequest: boolean;
}
export interface IgMessageShape {
  direction: 'INBOUND' | 'OUTBOUND'; kind: ObservationKind; media: MediaMarker | null; targetText: string | null;
  text: string; textTruncated: boolean;
}

function keyValue(record: NotificationRecord, field: IgDriverData['ig']['notification']['keyField']): string | null {
  switch (field) {
    case 'shortcut': return record.shortcutId;
    case 'tag': return record.tag;
    case 'key': return record.key;
  }
}

/** 'ignore': not a direct message (likes, comments, follows, the app's own notices); null: no stable key (C11-9). */
export function igThreadKeyOf(record: NotificationRecord, data: IgDriverData): IgThreadKey | 'ignore' | null {
  const n = data.ig.notification;
  const channel = record.channelId ?? '';
  const isRequest = n.requestChannelIds.includes(channel);
  if (!isRequest && !n.dmChannelIds.includes(channel)) return 'ignore';
  const value = keyValue(record, n.keyField);
  if (value === null || value === '') return null;
  const inbound = record.messages.find((m) => m.sender !== null && m.sender !== record.selfDisplayName);
  const raw = n.identityField === 'title' ? record.title
    : n.identityField === 'conversationTitle' ? record.conversationTitle
      : n.identityField === 'sender' ? (inbound?.sender ?? null) : null;
  const username = raw === null ? '' : normaliseUsername(raw);
  return {
    conversationKey: `ig:${value}`,
    keySource: n.keyField === 'shortcut' ? 'NOTIFICATION_SHORTCUT' : 'NOTIFICATION_CONVERSATION_ID',
    identity: username === '' || record.isGroupConversation ? null : { kind: 'IG_USERNAME', value: username },
    title: record.conversationTitle ?? record.title,
    isGroup: record.isGroupConversation,
    isMessageRequest: isRequest,
  };
}

export function classifyIgMessage(message: RecordMessage, record: NotificationRecord, data: IgDriverData): IgMessageShape {
  const title = record.title;
  const text = data.ig.notification.textPrefixedWithTitle && title !== null && message.text.startsWith(`${title}: `)
    ? message.text.slice(title.length + 2) : message.text;
  const direction = message.own ? 'OUTBOUND' as const : 'INBOUND' as const;
  const truncated = [...text].length === PHONE_LIMITS.notificationTextLimit;
  for (const p of data.ig.notification.patterns) {
    if (!new RegExp(p.regex, 'u').test(text)) continue;
    const media: MediaMarker | null = p.kind === 'MEDIA' ? { kind: p.mediaKind ?? 'other', caption: null } : null;
    return { direction, kind: p.kind, media, targetText: null, text, textTruncated: false };
  }
  return { direction, kind: 'TEXT', media: null, targetText: null, text, textTruncated: truncated };
}

/** The passive logout signal (spec §7.5 "Kısıtlama ekranı"): a recorded logout text in the record's title or text. */
export const isIgLoggedOutNotice = (record: NotificationRecord, data: IgDriverData): boolean =>
  data.loggedOutNotificationTexts.some((t) => (record.title ?? '').includes(t) || (record.text ?? '').includes(t));

const CONTROL_RE = /[\u0000-\u0008\u000b-\u001f\u007f-\u009f]/u;
const LONE_SURROGATE_RE = /[\ud800-\udbff](?![\udc00-\udfff])|(?<![\ud800-\udbff])[\udc00-\udfff]/u;

/** Acceptance gate 9 (TEXT_FIDELITY): characters Instagram's compose field cannot hold exactly — control characters
 *  other than the line feed and tab, lone surrogates and, when device experiment 5 recorded D-NEWLINE-SENDS-IG = yes
 *  (Task 30), any line feed. The text is refused, never changed. */
export function igCannotReproduce(text: string, opts: { refuseNewlines: boolean }): boolean {
  return CONTROL_RE.test(text) || LONE_SURROGATE_RE.test(text) || (opts.refuseNewlines && text.includes('\n'));
}
```

- [ ] **Step 4: Run it and see it pass**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/domain/apps/instagram-family && pnpm --filter @jeeta/phone exec tsc -p tsconfig.json --noEmit`
Expected: `Tests: 21 passed, 21 total` (ig-data 2, thread-parser 6, inbox-parser 6, notification 7); exit 0.

- [ ] **Step 5: Commit**

```bash
git add v2/services/phone/src/domain/apps/instagram-family/notification.ts v2/services/phone/src/domain/apps/instagram-family/notification.spec.ts \
  && git commit -m "feat(v2-phone): read Instagram notifications into thread keys and message kinds"
```

---

### Task 7: Reply and read targets carry the title and the answered text; titled rows in reconciliation (C12-1)

**Files:**
- Modify: `v2/services/phone/src/application/flows/app-flow.ts`, `v2/services/phone/src/application/flows/flow-runner.ts`, `v2/services/phone/src/application/observations/reconcile-thread.ts`, `v2/services/phone/src/application/flows/restart-recovery.ts` (all plan 11)
- Verify (no edit): `docs/v2/contracts.md` §6.5(e) already holds C12-1 (the merged reply/read targets and the "Sweep" bullet, D328)
- Test: `v2/services/phone/src/application/flows/reply-target.spec.ts`, `v2/services/phone/src/application/observations/reconcile-titled-rows.spec.ts`

**Interfaces:**
- Consumes: plan 11 Task 19 `AppFlow`, `ReplyTarget`, `ReadTarget`, `AppFlow.readIdentity(io)`; Task 21 `FlowRunner` (`OPEN_THREAD` step); Task 22 `RestartRecovery`; Task 25 `ReconcileThread` (`readThread`, `readOpenChat`, `readList`); plan 11 Tasks 10/11 `ObservedMessageRepository` (`v2/services/phone/src/application/ports/observed-message.repository.port.ts`, reached as `core.observations`) `findByMessageKey(tenantId, appAccountId, messageKey)`, `newestInbound(tenantId, threadId)`, `ThreadRepository.findByKey`, `ThreadRepository.listForAccount(tenantId, appAccountId)`; plan 11's test rigs `flowRig()`, `memoryWorld()`, `rows`.
- Produces: `ReplyTarget.title?: string | null`, `ReplyTarget.lastInboundText?: string | null`, `ReadTarget.lastInboundText?: string | null` (plan 13 Task 9 adds `ReadTarget.expectTexts?: readonly string[]` to the same interface, C13-6); the runner passes the thread's `lastTitle` and the answered observation's text; reconciliation maps a keyless chat-list row to a thread only by a title unique on the screen and among the account's non-group threads (`threadOfTitledRow(appAccountId, row, rows)`), reads it only when the opened chat proves the thread — `readOpenChat`'s `titled: { identity: ContactAddress | null } | null` argument; the chat's identity (header, else `readIdentity`) must equal the thread's, otherwise nothing is ingested and the journal row is `RECONCILE_READ FAILED TITLE_MISMATCH` (D328; plan 13 adds the weak-thread proof by `expectTexts` inside the same `titled` branch) — and refuses a keyed chat whose header names another strong identity (`RECONCILE_READ FAILED IDENTITY_MISMATCH`).

Instagram's inbox carries no conversation id, so the Instagram flow needs the thread's title and the text it answers
to find the row (Task 5). The fields are optional: the fixture driver and plan 13's WhatsApp driver ignore them.

- [ ] **Step 1: Write the failing tests**

`v2/services/phone/src/application/flows/reply-target.spec.ts`:

```ts
// v2/services/phone/src/application/flows/reply-target.spec.ts — plan 12 Task 7: the reply flow tells the driver the
// thread's title and the text it answers (Instagram picks the inbox row by them). Synthetic data only (spec §10.6).
import { CUSTOMER, flowRig } from '../../../test/support/flow-rig';
import type { ReplyTarget } from './app-flow';

describe('OPEN_THREAD passes the thread title and the answered text (plan 12)', () => {
  it('the driver sees the last notification title and the inbound text of replyToMessageKey', async () => {
    const rig = await flowRig();
    const seen: ReplyTarget[] = [];
    const inner = rig.flow.openForReply.bind(rig.flow);
    const flow = { ...rig.flow, openForReply: (io: Parameters<typeof inner>[0], t: ReplyTarget) => { seen.push(t); return inner(io, t); } };
    const ctx = await rig.context({}, { flow });
    expect(await rig.runner.run(ctx)).toMatchObject({ kind: 'settled', settlement: { state: 'SENT' } });
    expect(seen).toEqual([{ recipient: { kind: 'PHONE_E164', value: CUSTOMER }, text: 'Siparişiniz yolda 🚚', conversationKey: rig.thread.conversationKey, title: 'Kaya', lastInboundText: 'Merhaba' }]);
  });
});
```

`v2/services/phone/src/application/observations/reconcile-titled-rows.spec.ts`:

```ts
// v2/services/phone/src/application/observations/reconcile-titled-rows.spec.ts — plan 12 Task 7: chat-list rows without
// a conversation id (Instagram) and the header guard of a read. Synthetic data only (spec §10.6).
import { ok } from '@jeeta/kernel';
import { CUSTOMER, flowRig, type FlowRig } from '../../../test/support/flow-rig';
import type { AppFlow } from '../flows/app-flow';
import { createFlowRegistry } from '../../composition/flows';
import { MergeIdentity } from './merge-identity';
import { ReconcileThread } from './reconcile-thread';

function reconciler(rig: FlowRig, flow: AppFlow) {
  const merge = new MergeIdentity({ core: rig.core, conversation: { mergeContact: (i) => Promise.resolve(ok({ contactId: i.weakContactId })) } });
  return new ReconcileThread({
    core: rig.core, flows: createFlowRegistry([{ accountPackage: 'com.whatsapp.w4b', flow }]), lease: rig.lease, ui: rig.ui, adb: rig.sim.adb,
    ingest: rig.ingest, merge, riskGate: { accepted: () => true, lastReadAgeMs: () => 0 },
    device: () => ({ id: rig.device.id, serial: rig.sim.serial, ready: true }), timeZone: () => rig.sim.timeZone, stepTimeoutMs: 200, callTimeoutMs: 1_000,
  });
}
const keyless = (flow: AppFlow): AppFlow => ({ ...flow, parseChatList: (src) => flow.parseChatList(src)?.map((r) => ({ ...r, conversationKey: null })) ?? null });
const reads = (rig: FlowRig): string[] => rig.w.journal.rows.filter((r) => r.step === 'RECONCILE_READ').map((r) => `${r.status}:${r.code ?? ''}`);
const texts = (rig: FlowRig): string[] => rig.w.events.ofType('phone.im-inbound-observed').map((e) => (e.data as { text: string }).text);

describe('ReconcileThread with rows that show no conversation id (plan 12)', () => {
  it('a row maps to the one known thread with its title; the missed message is forwarded on that thread', async () => {
    const rig = await flowRig();
    rig.sim.customerWrites(CUSTOMER, 'Notification kaçtı');
    rig.sim.contact(CUSTOMER).unread = 0;
    await reconciler(rig, keyless(rig.flow)).execute({ id: 'job-1', payload: { appAccountId: rig.account.id, threadId: null, trigger: 'SWEEP' } });
    expect(reads(rig)).toEqual(['OK:READ_RECEIPT_SENT']);
    expect(texts(rig)).toEqual(['Merhaba', 'Notification kaçtı']);
  });

  it('a title two rows share, or no known thread has, is skipped: nothing is read', async () => {
    const rig = await flowRig();
    rig.sim.contact('+905000000002', 'Kaya');
    rig.sim.customerWrites('+905000000002', 'İkinci Kaya');
    rig.sim.contact('+905000000002').unread = 0;
    rig.sim.contact('+905000000003', 'Ece');
    rig.sim.customerWrites('+905000000003', 'Yeni kişi');
    rig.sim.contact('+905000000003').unread = 0;
    await reconciler(rig, keyless(rig.flow)).execute({ id: 'job-2', payload: { appAccountId: rig.account.id, threadId: null, trigger: 'SWEEP' } });
    expect(reads(rig)).toEqual([]);
    expect(texts(rig)).toEqual(['Merhaba']);
  });

  it('a chat whose header names another strong identity is not ingested (IDENTITY_MISMATCH)', async () => {
    const rig = await flowRig();
    rig.sim.customerWrites(CUSTOMER, 'Bu mesaj bu kişiye ait değil');
    const other: AppFlow = { ...rig.flow, parseThread: (src) => { const q = rig.flow.parseThread(src); return q === null ? null : { ...q, identity: { kind: 'PHONE_E164', value: '+905000000077' } }; } };
    await reconciler(rig, other).execute({ id: 'job-3', payload: { appAccountId: rig.account.id, threadId: rig.thread.id, trigger: 'OPERATOR' } });
    expect(reads(rig)).toEqual(['FAILED:IDENTITY_MISMATCH']);
    expect(texts(rig)).toEqual(['Merhaba']);
  });

  it('a row picked by its title whose chat shows another identity ingests nothing (TITLE_MISMATCH, D328)', async () => {
    const rig = await flowRig();
    rig.sim.customerWrites(CUSTOMER, 'Başka birinin mesajı');
    rig.sim.contact(CUSTOMER).unread = 0;
    const flow = keyless(rig.flow);
    const other: AppFlow = { ...flow, parseThread: (src) => { const q = flow.parseThread(src); return q === null ? null : { ...q, identity: { kind: 'PHONE_E164', value: '+905000000077' } }; } };
    await reconciler(rig, other).execute({ id: 'job-4', payload: { appAccountId: rig.account.id, threadId: null, trigger: 'SWEEP' } });
    expect(reads(rig)).toEqual(['FAILED:TITLE_MISMATCH']);
    expect(texts(rig)).toEqual(['Merhaba']);
  });
});
```

- [ ] **Step 2: Run them and see them fail**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/application/flows/reply-target.spec.ts src/application/observations/reconcile-titled-rows.spec.ts`
Expected: FAIL — reply-target: the target the driver saw has no `title` / `lastInboundText`
(`expect(received).toEqual(expected)`); reconcile-titled-rows: the keyless row is never read (`Received length: 0`,
first and fourth test), and the mismatching header is ingested.

- [ ] **Step 3: Implement**

`docs/v2/contracts.md` already holds C12-1 (merged with plan 13's C13-5/C13-6, D328): verify it is present —
`grep -n 'C12-1: ReplyTarget gains title and lastInboundText' docs/v2/contracts.md` and `grep -n 'Sweep\*\* (plans 12 C12-1, 13 C13-5; D328)' docs/v2/contracts.md`
each print one line in §6.5(e) — and run `pnpm contracts:check` from `v2/` (exit 0). Nothing is inserted. The
`app-flow.ts` block there also shows plan 13's `expectTexts`; this task adds only `lastInboundText` — add each field
only if the interface does not have it yet (if plan 13's Task 9 already rewrote `ReadTarget` as a multi-line
interface, add `lastInboundText?: string | null;` to it and keep its `expectTexts`).

`v2/services/phone/src/application/flows/app-flow.ts`:

```diff
--- a/v2/services/phone/src/application/flows/app-flow.ts
+++ b/v2/services/phone/src/application/flows/app-flow.ts
@@ -12,8 +12,10 @@
 export interface FlowFailure { code: FlowFailureCode; message: string }
 export const failure = (code: FlowFailureCode, message: string): Result<never, FlowFailure> => err({ code, message });
 
-export interface ReplyTarget { recipient: ContactAddress; text: string; conversationKey: string }
-export interface ReadTarget { conversationKey: string; identity: ContactAddress | null; title: string | null }
+/** Plan 12: `title` (the thread's last notification title) and `lastInboundText` (the text being answered) let an app
+ *  whose chat list shows no conversation id pick the inbox row (Instagram); optional, so a driver may ignore them. */
+export interface ReplyTarget { recipient: ContactAddress; text: string; conversationKey: string; title?: string | null; lastInboundText?: string | null }
+export interface ReadTarget { conversationKey: string; identity: ContactAddress | null; title: string | null; lastInboundText?: string | null }
 export type MessageShape = Pick<ObservedMessageInput, 'direction' | 'kind' | 'media' | 'targetText' | 'text' | 'textTruncated'>;
 
 export interface AppFlow {
```

`v2/services/phone/src/application/flows/flow-runner.ts`:

```diff
--- a/v2/services/phone/src/application/flows/flow-runner.ts
+++ b/v2/services/phone/src/application/flows/flow-runner.ts
@@ -127,9 +127,13 @@
       return on.ok && !on.value ? err({ code: 'IO', message: 'the screen is still off' }) : on;
     });
     await this.step(r, 'VERSION_CHECK', () => this.versionCheck(r));
+    const answered = await this.answeredText(ctx);
     await this.step(r, 'OPEN_THREAD', () => {                                                                         // 2
       r.composeMayHoldText = ctx.flow.textEntry === 'prefilled';
-      return ctx.flow.openForReply(r.io, { recipient: this.recipient(ctx), text: ctx.intent.text, conversationKey: ctx.thread?.conversationKey ?? '' });
+      return ctx.flow.openForReply(r.io, {
+        recipient: this.recipient(ctx), text: ctx.intent.text, conversationKey: ctx.thread?.conversationKey ?? '',
+        title: ctx.thread?.lastTitle ?? null, lastInboundText: answered,
+      });
     });
     const screen = await this.step(r, 'VERIFY_SCREEN', () => this.expectChat(r));
     const header = await this.step(r, 'VERIFY_RECIPIENT', () => Promise.resolve(this.verifyHeader(r, screen)));
@@ -151,6 +155,13 @@
     }
     await this.afterTap(r, 'TAP_DONE', () => this.tapSend(r));                                                         // 8
     return this.settleAfterTap(r, await this.verifyBubble(r));                                                         // 9, 10
+  }
+
+  /** The text of the inbound message this reply answers (plan 12: Instagram picks the inbox row by it), or null. */
+  private async answeredText(ctx: RunContext): Promise<string | null> {
+    if (ctx.intent.replyToMessageKey === null || ctx.intent.appAccountId === null) return null;
+    const row = await this.d.core.observations.findByMessageKey(this.d.core.tenantId, ctx.intent.appAccountId, ctx.intent.replyToMessageKey);
+    return row?.text ?? null;
   }
 
   private recipient(ctx: RunContext): { kind: 'PHONE_E164' | 'IG_USERNAME' | 'EMAIL' | 'THREAD_KEY'; value: string } {
```

(Plan 11's runner already passes `data: ctx.flow.data` to `createFlowIo` and already re-reads the screen at the start
of `permit()`; those two lines stay as they are.)

`v2/services/phone/src/application/observations/reconcile-thread.ts`:

```diff
--- a/v2/services/phone/src/application/observations/reconcile-thread.ts
+++ b/v2/services/phone/src/application/observations/reconcile-thread.ts
@@ -2,6 +2,7 @@
 // spec §7.5 "Uzlaştırma", "Süpürme", "Karşı tarafın kimliği"; C11-9.
 import type { AdbPort, ContactAddress, ReconcileTrigger } from '@jeeta/contracts';
 import type { JobResult } from '@jeeta/persistence';
+import type { ChatListRow } from '../../domain/apps/thread-queue';
 import { listRowDiffers } from '../../domain/reconcile/list-diff';
 import type { PhoneCore } from '../core';
 import type { AppFlow } from '../flows/app-flow';
@@ -61,25 +62,57 @@
 
   private async readThread(r: Read, thread: ThreadRecord): Promise<void> {
     const identity: ContactAddress | null = thread.identityKind !== null && thread.identityValue !== null ? { kind: thread.identityKind, value: thread.identityValue } : null;
-    const opened = await r.flow.openForRead(r.io, { conversationKey: thread.conversationKey, identity, title: thread.lastTitle });
+    const newest = await this.d.core.observations.newestInbound(this.d.core.tenantId, thread.id);
+    const opened = await r.flow.openForRead(r.io, { conversationKey: thread.conversationKey, identity, title: thread.lastTitle, lastInboundText: newest?.text ?? null });
     if (!opened.ok) { await this.journal(r, 'RECONCILE_READ', 'FAILED', opened.error.code); return; }
-    await this.readOpenChat(r, { conversationKey: thread.conversationKey, keySource: thread.keySource, known: identity, threadId: thread.id, isGroupHint: thread.isGroup });
+    await this.readOpenChat(r, { conversationKey: thread.conversationKey, keySource: thread.keySource, known: identity, threadId: thread.id, isGroupHint: thread.isGroup, titled: null });
   }
 
   /** The open chat: parse, prove a weak identity from the contact info, ingest the read, merge an upgraded identity. */
-  private async readOpenChat(r: Read, t: { conversationKey: string; keySource: ThreadRecord['keySource']; known: ContactAddress | null; threadId: string | null; isGroupHint: boolean }): Promise<void> {
+  private async readOpenChat(r: Read, t: {
+    conversationKey: string; keySource: ThreadRecord['keySource']; known: ContactAddress | null; threadId: string | null; isGroupHint: boolean;
+    /** D328: set when the chat was opened from a chat-list row without a key, picked by its title (`identity` = the
+     *  thread's identity, null for a weak thread); the opened chat must prove the thread before anything is ingested. */
+    titled: { identity: ContactAddress | null } | null;
+  }): Promise<void> {
     const src = await r.io.ui().pageSource();
     const q = src.ok ? r.flow.parseThread(src.value) : null;
     if (q === null) { await this.journal(r, 'RECONCILE_READ', 'FAILED', 'UNREADABLE'); return; }
-    let identity = q.identity ?? t.known;
+    // Plan 12: a chat whose header names someone other than the thread's strong identity is not this thread — nothing
+    // is ingested (an app that picks rows by title, Instagram, must never file one person's messages under another).
+    if (t.known !== null && q.identity !== null && !this.sameAddress(q.identity, t.known)) {
+      await this.journal(r, 'RECONCILE_READ', 'FAILED', 'IDENTITY_MISMATCH');
+      return;
+    }
+    // D328 (C12-1): a row picked by its title is read only when the opened chat proves the thread — the identity the
+    // chat shows (its header, else the contact or profile screen; on Instagram the header username) equals the
+    // thread's. Otherwise nothing is ingested: TITLE_MISMATCH. A weak thread cannot be proven here (plan 13 Task 10 adds
+    // its proof by the newest inbound texts, `expectTexts`, inside this branch).
+    let proven: ContactAddress | null = null;
+    if (t.titled !== null) {
+      proven = q.identity;
+      if (proven === null && !q.isGroup) {
+        const read = await r.flow.readIdentity(r.io);
+        if (read.ok) proven = read.value.identity;
+      }
+      if (t.titled.identity === null || proven === null || !this.sameAddress(proven, t.titled.identity)) {
+        await this.journal(r, 'RECONCILE_READ', 'FAILED', 'TITLE_MISMATCH');
+        return;
+      }
+    }
+    let identity = q.identity ?? proven ?? t.known;
     if (identity === null && !q.isGroup && !t.isGroupHint) {
       const read = await r.flow.readIdentity(r.io);
@@ -97,18 +130,40 @@
     let reads = 0;
     for (const row of rows) {
       if (reads >= (this.d.maxListReads ?? 5) || !r.grant.isCurrent()) break;
-      if (row.conversationKey === null) continue;
-      const existing = await c.threads.findByKey(c.tenantId, r.account.id, row.conversationKey);
+      const titled = row.conversationKey === null;
+      const existing = row.conversationKey !== null
+        ? await c.threads.findByKey(c.tenantId, r.account.id, row.conversationKey)
+        : await this.threadOfTitledRow(r.account.id, row, rows);
+      const conversationKey = row.conversationKey ?? existing?.conversationKey ?? null;
+      if (conversationKey === null) continue;
       const last = existing === null ? null : await c.observations.lastMatched(c.tenantId, existing.id);
       if (!listRowDiffers(row, last)) continue;
       const tapped = await r.flow.openListRow(r.io, row);
       if (!tapped.ok) { await this.journal(r, 'RECONCILE_READ', 'FAILED', tapped.error.code); continue; }
       reads++;
       const known: ContactAddress | null = existing !== null && existing.identityKind !== null && existing.identityValue !== null ? { kind: existing.identityKind, value: existing.identityValue } : null;
-      await this.readOpenChat(r, { conversationKey: row.conversationKey, keySource: existing?.keySource ?? 'TITLE_NUMBER', known, threadId: existing?.id ?? null, isGroupHint: row.isGroup });
+      // D328: a titled row passes no `known` (a title is never proof, so IDENTITY_MISMATCH does not fire for it); the
+      // opened chat must prove the thread instead (`titled`).
+      await this.readOpenChat(r, {
+        conversationKey, keySource: existing?.keySource ?? 'TITLE_NUMBER', known: titled ? null : known, threadId: existing?.id ?? null,
+        isGroupHint: row.isGroup, titled: titled ? { identity: known } : null,
+      });
       const back = await r.flow.openChatList(r.io);
       if (!back.ok) break;
     }
+  }
+
+  /** Plan 12 (D328): a row with no conversation id on screen (Instagram) belongs to the one known, non-group thread
+   *  whose last title it shows — only when that title is unique on the screen and among the account's non-group
+   *  threads; else it is skipped (new conversations come from notifications; the proof in readOpenChat guards the read). */
+  private async threadOfTitledRow(appAccountId: string, row: ChatListRow, rows: readonly ChatListRow[]): Promise<ThreadRecord | null> {
+    if (rows.filter((x) => x.title === row.title).length !== 1) return null;
+    const c = this.d.core;
+    const hits = (await c.threads.listForAccount(c.tenantId, appAccountId)).filter((t) => !t.isGroup && t.lastTitle === row.title);
+    return hits.length === 1 ? (hits[0] ?? null) : null;
+  }
+
+  private sameAddress(a: ContactAddress, b: ContactAddress): boolean {
+    return a.kind === b.kind && a.value === b.value;
   }
 
   private async journal(r: Read, step: 'RECONCILE_READ' | 'CHAT_LIST_READ' | 'GO_HOME', status: 'OK' | 'FAILED', code: string | null): Promise<void> {
```

`v2/services/phone/src/application/flows/restart-recovery.ts`:

```diff
--- a/v2/services/phone/src/application/flows/restart-recovery.ts
+++ b/v2/services/phone/src/application/flows/restart-recovery.ts
@@ -51,7 +51,8 @@
           await this.d.ui.resetIme(device.serial, grant);
           const io = createFlowIo({ serial: device.serial, guard: grant, adb: this.d.adb, ui: () => this.d.ui.current(), stepTimeoutMs: this.d.stepTimeoutMs, callTimeoutMs: this.d.callTimeoutMs, data: flow.data });
           const identity = thread.identityKind !== null && thread.identityValue !== null ? { kind: thread.identityKind, value: thread.identityValue } : null;
-          const opened = await flow.openForRead(io, { conversationKey: thread.conversationKey, identity, title: thread.lastTitle });
+          const newest = await c.observations.newestInbound(t, thread.id);
+          const opened = await flow.openForRead(io, { conversationKey: thread.conversationKey, identity, title: thread.lastTitle, lastInboundText: newest?.text ?? null });
           if (opened.ok) {
             const ctx: RunContext = { intent, account, device, thread, flow, grant, knownVersion: null, versionValidated: true, recipientIsPairedProbe: false, timeZone: this.d.timeZone() };
             // An anchor that is not on screen proves nothing (count = no fallback slice).
```

- [ ] **Step 4: Run them and see them pass; plan 11's application lane stays green**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/application src/domain && pnpm --filter @jeeta/phone exec tsc -p tsconfig.json --noEmit`
Expected: every suite passes (plan 11's application and domain suites, `reply-target` 1, `reconcile-titled-rows` 4,
and Tasks 2–6); exit 0.

- [ ] **Step 5: Commit**

```bash
git add v2/services/phone/src/application/flows/app-flow.ts v2/services/phone/src/application/flows/flow-runner.ts \
  v2/services/phone/src/application/observations/reconcile-thread.ts v2/services/phone/src/application/flows/restart-recovery.ts \
  v2/services/phone/src/application/flows/reply-target.spec.ts v2/services/phone/src/application/observations/reconcile-titled-rows.spec.ts \
  && git commit -m "feat(v2-phone): give drivers the thread title and the answered text, and map titled rows"
```

---

### Task 8: The Instagram flow (the business app)

**Files:**
- Create: `v2/services/phone/src/application/flows/com.instagram.android/instagram.flow.ts`
- Test: `v2/services/phone/src/application/flows/com.instagram.android/instagram.flow.spec.ts`

**Interfaces:**
- Consumes: Tasks 2–7; plan 11 Task 19 `AppFlow`, `FlowIo` (`screen(data)`, `tapOn(chain)`, `key(code)`, `launch(pkg)`, `openUrl(url, pkg)`, `ui()`), `createFlowIo(deps)`, `failure(code, message)`; plan 11 Task 18 `ThreadKeyInfo`.
- Produces: `createInstagramFlow(data: IgDriverData, opts?: InstagramFlowOptions): AppFlow` with `textEntry: 'after-tap-intended'`; `interface InstagramFlowOptions { refuseNewlines?: boolean }`; `NAVIGATION_STEPS = 6`; failure messages starting `AMBIGUOUS_ROW`, `ROW_NOT_FOUND`, `NO_RECORDED_ACCEPT`.

One implementation for the Instagram family (spec §7.5 "Sürücüler"). The business app walks to its inbox (BACK out
of a chat or profile, launch from home, the recorded inbox entry from the feed; a restriction, login, update prompt,
settings screen or dialog is never walked past — the runner's `VERIFY_SCREEN` or the login check applies the rule),
tries the default view, the recorded folders and the requests folder, and opens the one row that fits. The probe role
opens `https://ig.me/m/<username>` (Task 9). `readIdentity` reads the header's username, else taps the header, reads
the profile's username and goes BACK. `acceptMessageRequest` acts only on a `MESSAGE_REQUEST` screen with a recorded
accept control and checks the screen changed. The Send button is not here (`send-tap.ts`).

- [ ] **Step 1: Write the failing test**

`v2/services/phone/src/application/flows/com.instagram.android/instagram.flow.spec.ts`:

```ts
// v2/services/phone/src/application/flows/com.instagram.android/instagram.flow.spec.ts — the Instagram-family AppFlow
// on the simulated phone with SYNTHETIC data (ig-synthetic.ts); the real app is proven by Tasks 21, 23, 24.
import { FakeClock } from '@jeeta/kernel';
import type { LeaseGuard } from '@jeeta/contracts';
import { CUSTOMER_IG, PROBE, SYN_BUSINESS_DATA } from '../../../../test/support/ig-synthetic';
import { IgPhoneSim } from '../../../../test/support/ig-sim';
import { createFlowIo, type FlowIo } from '../flow-io';
import { createInstagramFlow } from './instagram.flow';

const live = (): LeaseGuard => ({ token: 't:1', signal: new AbortController().signal, isCurrent: () => true });
async function rig(): Promise<{ sim: IgPhoneSim; io: FlowIo; screen: () => Promise<string> }> {
  const sim = new IgPhoneSim(new FakeClock('2026-10-02T10:00:00.000Z'));
  await sim.appium.ensureSession(sim.serial);
  const io = createFlowIo({ serial: sim.serial, guard: live(), adb: sim.adb, ui: () => sim.appium, stepTimeoutMs: 200, callTimeoutMs: 500, data: SYN_BUSINESS_DATA });
  const screen = async (): Promise<string> => { const s = await io.screen(SYN_BUSINESS_DATA); return s.ok ? s.value.screenClass : `error:${s.error.code}`; };
  return { sim, io, screen };
}
const business = createInstagramFlow(SYN_BUSINESS_DATA);
const customer = { kind: 'IG_USERNAME' as const, value: CUSTOMER_IG.username };

describe('Instagram flow — the business app (spec §7.5 "Instagram yanıtı, gelen kutusu satırından")', () => {
  it('reaches the inbox from home: launch, the recorded inbox entry from the feed', async () => {
    const { sim, io, screen } = await rig();
    expect(await business.openChatList(io)).toEqual({ ok: true, value: undefined });
    expect(await screen()).toBe('CHAT_LIST');
    sim.receive(sim.business, CUSTOMER_IG, 'Merhaba');
    sim.business.open(CUSTOMER_IG.username);
    expect(await business.openChatList(io)).toEqual({ ok: true, value: undefined });   // BACK out of a chat
    expect(await screen()).toBe('CHAT_LIST');
  });

  it('opens the reply from the row of the conversation: the header then names the customer', async () => {
    const { sim, io } = await rig();
    sim.receive(sim.business, CUSTOMER_IG, 'Siparişim nerede?');
    sim.receive(sim.business, PROBE, 'Merhaba');
    expect(await business.openForReply(io, { recipient: customer, text: 'x', conversationKey: 'ig:k', title: CUSTOMER_IG.displayName, lastInboundText: 'Siparişim nerede?' })).toEqual({ ok: true, value: undefined });
    const src = await io.ui().pageSource();
    expect(src.ok && business.parseThread(src.value)?.identity).toEqual(customer);
  });

  it('two rows with the customer\'s display name: the text decides; a row that fits nobody is ROW_NOT_FOUND; never a guess', async () => {
    const { sim, io } = await rig();
    sim.receive(sim.business, CUSTOMER_IG, 'Birinci');
    sim.receive(sim.business, { username: 'ikinci-musteri', displayName: CUSTOMER_IG.displayName }, 'İkinci');
    expect(await business.openForReply(io, { recipient: customer, text: 'x', conversationKey: 'k', title: CUSTOMER_IG.displayName, lastInboundText: null }))
      .toMatchObject({ ok: false, error: { code: 'UI_STEP_FAILED', message: expect.stringMatching(/^AMBIGUOUS_ROW/) } });
    expect(await business.openForReply(io, { recipient: { kind: 'IG_USERNAME', value: 'ikinci-musteri' }, text: 'x', conversationKey: 'k', title: CUSTOMER_IG.displayName, lastInboundText: 'İkinci' }))
      .toEqual({ ok: true, value: undefined });
    const src = await io.ui().pageSource();
    expect(src.ok && business.parseThread(src.value)?.identity).toEqual({ kind: 'IG_USERNAME', value: 'ikinci-musteri' });
    expect(await business.openForReply(io, { recipient: { kind: 'IG_USERNAME', value: 'yok' }, text: 'x', conversationKey: 'k', title: 'Yok', lastInboundText: null }))
      .toMatchObject({ ok: false, error: { message: expect.stringMatching(/^ROW_NOT_FOUND/) } });
  });

  it('a weak thread is read only from a row whose title AND preview fit; the requests folder is searched last', async () => {
    const { sim, io, screen } = await rig();
    sim.receive(sim.business, CUSTOMER_IG, 'Yeni biriyim', { request: true });
    expect(await business.openForRead(io, { conversationKey: 'k', identity: null, title: CUSTOMER_IG.displayName, lastInboundText: null })).toMatchObject({ ok: false });
    expect(await business.openForRead(io, { conversationKey: 'k', identity: null, title: CUSTOMER_IG.displayName, lastInboundText: 'Yeni biriyim' })).toEqual({ ok: true, value: undefined });
    expect(await screen()).toBe('MESSAGE_REQUEST');
  });

  it('accepts a message request only on its screen, then the chat is open', async () => {
    const { sim, io, screen } = await rig();
    sim.receive(sim.business, CUSTOMER_IG, 'İstek', { request: true });
    sim.foreground = sim.business.pkg;
    sim.business.open(CUSTOMER_IG.username);
    expect(await business.acceptMessageRequest(io)).toEqual({ ok: true, value: undefined });
    expect(await screen()).toBe('CHAT');
    expect(await business.acceptMessageRequest(io)).toMatchObject({ ok: false, error: { message: 'not a message request (CHAT)' } });
    const noAccept = createInstagramFlow({ ...SYN_BUSINESS_DATA, selectors: { ...SYN_BUSINESS_DATA.selectors, acceptButton: [] } });
    sim.receive(sim.business, PROBE, 'İstek 2', { request: true });
    sim.business.open(PROBE.username);
    expect(await noAccept.acceptMessageRequest(io)).toMatchObject({ ok: false, error: { message: expect.stringMatching(/^NO_RECORDED_ACCEPT/) } });
  });

  it('a restriction on the way is never walked past: the open step stops and the screen is RESTRICTION for the runner to halt', async () => {
    const { sim, io, screen } = await rig();
    sim.receive(sim.business, CUSTOMER_IG, 'Merhaba');
    sim.business.restricted = true;
    sim.foreground = sim.business.pkg;
    expect(await business.openForReply(io, { recipient: customer, text: 'x', conversationKey: 'k', title: CUSTOMER_IG.displayName, lastInboundText: 'Merhaba' })).toEqual({ ok: true, value: undefined });
    expect(await screen()).toBe('RESTRICTION');
  });

  it('types after TAP_INTENDED, never refuses Turkish, emoji or line breaks; refuses control characters, and line breaks under Task 30', () => {
    expect(business.textEntry).toBe('after-tap-intended');
    expect(business.cannotReproduce('Merhaba Ayşe 😀\nikinci satır')).toBe(false);
    expect(business.cannotReproduce('a\u0007b')).toBe(true);
    expect(createInstagramFlow(SYN_BUSINESS_DATA, { refuseNewlines: true }).cannotReproduce('a\nb')).toBe(true);
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/application/flows/com.instagram.android`
Expected: FAIL — `Cannot find module './instagram.flow'`.

- [ ] **Step 3: Implement**

`v2/services/phone/src/application/flows/com.instagram.android/instagram.flow.ts`:

```ts
// v2/services/phone/src/application/flows/com.instagram.android/instagram.flow.ts — the AppFlow of the Instagram family
// (spec §7.5 "Sürücüler"; plan 11 C11-3). One implementation over IgDriverData: the BUSINESS app opens a reply from the
// inbox row that carried the message ("Instagram yanıtı, gelen mesajı taşıyan gelen kutusu satırından açılan sohbete
// yazılır"), the PROBE app opens its one chat by ig.me and lets the runner verify the header ("ig.me bağlantısı yalnız
// aynı akışta sohbet ya da profil başlığından doğrulanmış kullanıcı adıyla kullanılır"). Text is typed only after
// TAP_INTENDED (spec §7.5 step 7). The Send button is not here (send-tap.ts, spec §13.2 rule 8).
import { ok, type Result } from '@jeeta/kernel';
import type { ContactAddress, NotificationRecord, UiSelectorChain } from '@jeeta/contracts';
import type { IgDriverData } from '../../../domain/apps/instagram-family/ig-data';
import { labelOf, nodeOf, normaliseUsername } from '../../../domain/apps/instagram-family/ig-tree';
import { parseIgInbox, pickInboxRow, type RowTarget } from '../../../domain/apps/instagram-family/inbox-parser';
import { classifyIgMessage, igCannotReproduce, igThreadKeyOf, isIgLoggedOutNotice } from '../../../domain/apps/instagram-family/notification';
import { parseIgThread } from '../../../domain/apps/instagram-family/thread-parser';
import type { ChatListRow } from '../../../domain/apps/thread-queue';
import type { RecordMessage } from '../../../domain/notifications/candidates';
import { parseUiDump } from '../../../domain/ui/ui-dump';
import { failure, type AppFlow, type FlowFailure, type MessageShape, type ReadTarget, type ReplyTarget } from '../app-flow';
import type { FlowIo } from '../flow-io';
import type { ThreadKeyInfo } from '../../observations/ingest-observations';

/** How many screens openChatList walks (BACK, launch, the inbox entry) before it gives up. */
export const NAVIGATION_STEPS = 6;

const uiFailure = (e: { code: string; message: string }): Result<never, FlowFailure> =>
  failure(e.code === 'LEASE_STALE' ? 'LEASE_LOST' : 'UI_STEP_FAILED', `${e.code}: ${e.message}`);

export interface InstagramFlowOptions {
  /** Device experiment 5 recorded D-NEWLINE-SENDS-IG = yes (Task 30): texts with a line feed are refused. */
  refuseNewlines?: boolean;
}

export function createInstagramFlow(data: IgDriverData, opts: InstagramFlowOptions = {}): AppFlow {
  const pkg = data.packageName;
  const sel = (name: string): UiSelectorChain | null => {
    const c = data.selectors[name];
    return c !== undefined && c.length > 0 ? c : null;
  };

  async function screenClass(io: FlowIo): Promise<Result<{ cls: string; src: string }, FlowFailure>> {
    const s = await io.screen(data);
    return s.ok ? ok({ cls: s.value.screenClass, src: s.value.pageSource }) : uiFailure(s.error);
  }

  async function tap(io: FlowIo, chain: UiSelectorChain): Promise<Result<void, FlowFailure>> {
    const t = await io.tapOn(chain);
    return t.ok ? ok(undefined) : uiFailure(t.error);
  }

  /** From wherever the app is, to its direct-message inbox (BACK out of a chat or a profile, launch from home, the
   *  recorded inbox entry from the feed). 'blocked': a restriction, a login, an update prompt, a settings screen or a
   *  dialog is on screen — never walked past; the caller's own screen check (the runner's VERIFY_SCREEN, the login check)
   *  applies the halt or the dialog policy (spec §7.5). */
  async function toInbox(io: FlowIo): Promise<Result<'inbox' | 'blocked', FlowFailure>> {
    for (let i = 0; i < NAVIGATION_STEPS; i++) {
      const s = await screenClass(io);
      if (!s.ok) return s;
      switch (s.value.cls) {
        case 'CHAT_LIST': return ok('inbox');
        case 'RESTRICTION': case 'LOGIN': case 'UPDATE_PROMPT': case 'SYSTEM_DIALOG': case 'SETTINGS_SENSITIVE': return ok('blocked');
        case 'CHAT': case 'PROFILE': case 'MESSAGE_REQUEST': case 'CONTACT_INFO': {
          const k = await io.key('KEYCODE_BACK');
          if (!k.ok) return uiFailure(k.error);
          break;
        }
        case 'HOME': {
          const l = await io.launch(pkg);
          if (!l.ok) return uiFailure(l.error);
          break;
        }
        default: {
          const entry = sel('directEntry');
          const tree = parseUiDump(s.value.src);
          const visible = entry !== null && tree !== null && nodeOf(tree, entry) !== null;
          const r = visible && entry !== null ? await io.tapOn(entry) : await io.key('KEYCODE_BACK');
          if (!r.ok) return uiFailure(r.error);
        }
      }
    }
    return failure('UI_STEP_FAILED', 'the inbox was not reached');
  }

  /** The inbox (then each recorded folder, then the requests folder) until exactly one row fits the target. */
  async function openRow(io: FlowIo, target: RowTarget): Promise<Result<void, FlowFailure>> {
    const inbox = await toInbox(io);
    if (!inbox.ok) return inbox;
    if (inbox.value === 'blocked') return ok(undefined);
    const views: Array<UiSelectorChain | null> = [null, ...data.ig.folders];
    const requests = sel('requestsEntry');
    if (requests !== null) views.push(requests);
    for (const view of views) {
      if (view !== null) {
        const moved = await tap(io, view);
        if (!moved.ok) continue;
      }
      const src = await io.ui().pageSource();
      if (!src.ok) return uiFailure(src.error);
      const rows = parseIgInbox(src.value, data);
      if (rows === null) continue;
      const pick = pickInboxRow(rows, target);
      if (pick.kind === 'ambiguous') return failure('UI_STEP_FAILED', `AMBIGUOUS_ROW: ${pick.count} rows fit; a display name is never proof`);
      if (pick.kind === 'row') return openListRow(io, pick.row);
    }
    return failure('UI_STEP_FAILED', 'ROW_NOT_FOUND: no inbox row carries this conversation');
  }

  async function openListRow(io: FlowIo, row: ChatListRow): Promise<Result<void, FlowFailure>> {
    return tap(io, [{ strategy: 'structural', value: row.handle }]);
  }

  /** The probe app: ig.me with the username the runner then verifies in the chat header (VERIFY_RECIPIENT). */
  async function openByLink(io: FlowIo, identity: ContactAddress | null): Promise<Result<void, FlowFailure>> {
    if (identity === null || identity.kind !== 'IG_USERNAME') return failure('RECIPIENT_UNKNOWN', 'no username to open');
    const opened = await io.openUrl(`https://ig.me/m/${encodeURIComponent(identity.value)}`, pkg);
    return opened.ok ? ok(undefined) : uiFailure(opened.error);
  }

  const username = (a: ContactAddress | null): string | null => (a !== null && a.kind === 'IG_USERNAME' ? a.value : null);

  return {
    packageName: pkg,
    data,
    textEntry: 'after-tap-intended',
    cannotReproduce: (text) => igCannotReproduce(text, { refuseNewlines: opts.refuseNewlines ?? false }),
    threadKeyOf: (record: NotificationRecord): ThreadKeyInfo | 'ignore' | null => igThreadKeyOf(record, data),
    classifyMessage: (message: RecordMessage, record: NotificationRecord): MessageShape => classifyIgMessage(message, record, data),
    isLoggedOutNotice: (record) => isIgLoggedOutNotice(record, data),
    parseThread: (pageSource) => parseIgThread(pageSource, data),
    parseChatList: (pageSource) => parseIgInbox(pageSource, data),

    openForReply(io: FlowIo, target: ReplyTarget) {
      if (data.ig.role === 'PROBE') return openByLink(io, target.recipient);
      return openRow(io, { title: target.title ?? null, username: username(target.recipient), lastInboundText: target.lastInboundText ?? null, requirePreview: false });
    },
    openForRead(io: FlowIo, target: ReadTarget) {
      if (data.ig.role === 'PROBE') return openByLink(io, target.identity);
      const user = username(target.identity);
      return openRow(io, { title: target.title, username: user, lastInboundText: target.lastInboundText ?? null, requirePreview: user === null });
    },
    async openChatList(io: FlowIo) {
      const r = await toInbox(io);
      return r.ok ? ok(undefined) : r;
    },
    openListRow,
    /** The header's username, else the profile's (header tapped, read, BACK). A display name is never an identity. */
    async readIdentity(io: FlowIo) {
      const src = await io.ui().pageSource();
      if (!src.ok) return uiFailure(src.error);
      const q = parseIgThread(src.value, data);
      if (q === null) return failure('UI_STEP_FAILED', 'not a conversation screen');
      if (q.identity !== null) return ok({ identity: q.identity, title: q.title });
      const header = sel('threadHeader');
      const profileUser = sel('profileUsername');
      if (header === null || profileUser === null) return ok({ identity: null, title: q.title });
      const opened = await tap(io, header);
      if (!opened.ok) return opened;
      const s = await screenClass(io);
      if (!s.ok) return s;
      const tree = s.value.cls === 'PROFILE' ? parseUiDump(s.value.src) : null;
      const node = tree === null ? null : nodeOf(tree, profileUser);
      const back = await io.key('KEYCODE_BACK');
      if (!back.ok) return uiFailure(back.error);
      const value = node === null ? '' : normaliseUsername(labelOf(node));
      return ok({ identity: value === '' ? null : { kind: 'IG_USERNAME' as const, value }, title: q.title });
    },
    async acceptMessageRequest(io: FlowIo) {
      const s = await screenClass(io);
      if (!s.ok) return s;
      if (s.value.cls !== 'MESSAGE_REQUEST') return failure('UI_STEP_FAILED', `not a message request (${s.value.cls})`);
      const accept = sel('acceptButton');
      if (accept === null) return failure('UI_STEP_FAILED', 'NO_RECORDED_ACCEPT: no accept control was recorded for this version');
      const tapped = await tap(io, accept);
      if (!tapped.ok) return tapped;
      const after = await screenClass(io);
      if (!after.ok) return after;
      return after.value.cls === 'MESSAGE_REQUEST' ? failure('UI_STEP_FAILED', 'the request screen is still shown') : ok(undefined);
    },
  };
}
```

- [ ] **Step 4: Run it and see it pass**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/application/flows/com.instagram.android`
Expected: `Tests: 7 passed, 7 total`.

- [ ] **Step 5: Commit**

```bash
git add v2/services/phone/src/application/flows/com.instagram.android \
  && git commit -m "feat(v2-phone): drive the Instagram business app from its inbox rows"
```

---

### Task 9: The Instagram Lite flow (the probe app)

**Files:**
- Create: `v2/services/phone/src/application/flows/com.instagram.lite/instagram-lite.flow.ts`
- Test: `v2/services/phone/src/application/flows/com.instagram.lite/instagram-lite.flow.spec.ts`

**Interfaces:**
- Consumes: Task 8 `createInstagramFlow`; Task 2 `IgDriverData`; Task 3 `IgPhoneSim`.
- Produces: `createInstagramLiteFlow(data: IgDriverData): AppFlow` (throws unless `data.ig.role === 'PROBE'`).

Spec §7.5 "Prob hesapları": the probe account runs in Instagram Lite (`D-IG-PROBE-APP` = `lite`; Task 26 is the other
branch). The flow of each package lives in `application/flows/<package>/` (contracts §9.3); Lite is the same
implementation over the probe's own recorded data: `ig.me` with the username the runner then verifies in the header.

- [ ] **Step 1: Write the failing test**

`v2/services/phone/src/application/flows/com.instagram.lite/instagram-lite.flow.spec.ts`:

```ts
// v2/services/phone/src/application/flows/com.instagram.lite/instagram-lite.flow.spec.ts — the probe app's AppFlow on the
// simulated phone with SYNTHETIC data (ig-synthetic.ts); the real Lite app is proven by Tasks 21, 23, 24.
import { FakeClock } from '@jeeta/kernel';
import type { LeaseGuard } from '@jeeta/contracts';
import { BUSINESS, SYN_BUSINESS_DATA, SYN_PROBE_DATA } from '../../../../test/support/ig-synthetic';
import { IgPhoneSim } from '../../../../test/support/ig-sim';
import { createFlowIo } from '../flow-io';
import { createInstagramLiteFlow } from './instagram-lite.flow';

const live = (): LeaseGuard => ({ token: 't:1', signal: new AbortController().signal, isCurrent: () => true });

describe('Instagram flow — the probe app (spec §7.5 "Prob hesapları": Instagram Lite)', () => {
  it('opens its chat with the business by ig.me; the identity comes from the profile and the chat is shown again', async () => {
    const sim = new IgPhoneSim(new FakeClock('2026-10-02T10:00:00.000Z'));
    await sim.appium.ensureSession(sim.serial);
    const lite = createInstagramLiteFlow(SYN_PROBE_DATA);
    const pio = createFlowIo({ serial: sim.serial, guard: live(), adb: sim.adb, ui: () => sim.appium, stepTimeoutMs: 200, callTimeoutMs: 500, data: SYN_PROBE_DATA });
    expect(await lite.openForReply(pio, { recipient: { kind: 'IG_USERNAME', value: BUSINESS.username }, text: 'x', conversationKey: '' })).toEqual({ ok: true, value: undefined });
    expect(sim.foreground).toBe(sim.probe.pkg);
    expect(await lite.readIdentity(pio)).toEqual({ ok: true, value: { identity: { kind: 'IG_USERNAME', value: BUSINESS.username }, title: BUSINESS.displayName } });
    expect(sim.probe.screen).toEqual({ kind: 'thread', peer: BUSINESS.username });
    expect(await lite.openForReply(pio, { recipient: { kind: 'PHONE_E164', value: '+905000000001' }, text: 'x', conversationKey: '' })).toMatchObject({ ok: false, error: { code: 'RECIPIENT_UNKNOWN' } });
    expect(() => createInstagramLiteFlow(SYN_BUSINESS_DATA)).toThrow(/not a PROBE app/);
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/application/flows/com.instagram.lite`
Expected: FAIL — `Cannot find module './instagram-lite.flow'`.

- [ ] **Step 3: Implement**

`v2/services/phone/src/application/flows/com.instagram.lite/instagram-lite.flow.ts`:

```ts
// v2/services/phone/src/application/flows/com.instagram.lite/instagram-lite.flow.ts — the probe app's AppFlow (spec
// §7.5 "Prob hesapları": Instagram Lite). The same implementation as the business app over the probe's own recorded
// data (role PROBE: ig.me + the header check; no inbox); kept as its own file so the flow of each package lives in
// application/flows/<package>/ (contracts §9.3).
import type { IgDriverData } from '../../../domain/apps/instagram-family/ig-data';
import type { AppFlow } from '../app-flow';
import { createInstagramFlow } from '../com.instagram.android/instagram.flow';

export function createInstagramLiteFlow(data: IgDriverData): AppFlow {
  if (data.ig.role !== 'PROBE') throw new Error(`createInstagramLiteFlow: ${data.packageName} data is not a PROBE app's`);
  return createInstagramFlow(data);
}
```

- [ ] **Step 4: Run it and see it pass**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/application/flows/com.instagram.lite`
Expected: `Tests: 1 passed, 1 total`.

- [ ] **Step 5: Commit**

```bash
git add v2/services/phone/src/application/flows/com.instagram.lite \
  && git commit -m "feat(v2-phone): drive the Instagram Lite probe app by ig.me"
```

---

### Task 10: The login check reaches the chat list (C12-2)

**Files:**
- Modify: `v2/services/phone/src/application/apps/app-watch.ts` (plan 11 Task 29, method `loginTick`)
- Verify (no edit): `docs/v2/contracts.md` §6.5(e) "Restriction and login" already holds C12-2 (D325)
- Test: `v2/services/phone/src/application/apps/login-check.spec.ts`

**Interfaces:**
- Consumes: plan 11 Task 29 `AppWatch` (`touch(accountId)`, `loginTick()`), `AppFlow.openChatList(io)`; Task 8; Task 3.
- Produces: `loggedIn: true` only after `CHAT_LIST` or `CHAT` is reached; `LOGIN` → `LOGGED_OUT` halt, `RESTRICTION` → `TEMPORARY_BLOCK` halt (unchanged); any other end screen is inconclusive: the check runs again at the next tick (60 s) instead of waiting 30 idle minutes, and a second inconclusive check in a row records `loggedIn: false` (`app-state-changed{LOGIN}`, `phone.app` down) without a halt; `LOGIN_MISSES_FOR_LOGGED_OUT = 2`.

Instagram opens on its feed, which no screen rule names (`UNKNOWN`). Plan 11's check took any classified screen as a
session; this one walks to the inbox first. Instagram's login screen cannot be recorded (Task 32, "deliberately not"),
so a logged-out app ends the walk on an unclassified screen: one such end may be a passing popup, two in a row a
minute apart mean the session is gone. That keeps spec B2's "≤ 35 dk" for a logged-out app (30 idle minutes + one
re-check) without halting the channel for 24 hours on a guess.

- [ ] **Step 1: Write the failing test**

`v2/services/phone/src/application/apps/login-check.spec.ts`:

```ts
// v2/services/phone/src/application/apps/login-check.spec.ts — plan 12 Task 10: the active login check proves a session
// only by reaching the chat list (spec §7.5 "etkin denetim"). Synthetic Instagram screens (ig-sim) only (spec §10.6).
import { RawAdbUiDriver } from '../../adapters/outbound/adb/raw-adb-ui-driver.adapter';
import { createFlowRegistry } from '../../composition/flows';
import { FakeAppium } from '../../../test/fakes/fake-host.fake';
import { IgPhoneSim } from '../../../test/support/ig-sim';
import { BUSINESS, SYN_BUSINESS_DATA } from '../../../test/support/ig-synthetic';
import { memoryWorld } from '../../../test/support/memory-world';
import { accountRow, deviceRow, T } from '../../../test/support/rows';
import { createInstagramFlow } from '../flows/com.instagram.android/instagram.flow';
import { DeviceLease } from '../lease/device-lease';
import { UiBackendManager } from '../ui/ui-backend-manager';
import { AppWatch } from './app-watch';

async function rig(data = SYN_BUSINESS_DATA) {
  const w = memoryWorld();
  const sim = new IgPhoneSim(w.clock);
  const d = deviceRow({ serial: sim.serial });
  await w.devices.insertSeen(null as never, d);
  const account = accountRow(d.id, { channel: 'INSTAGRAM', packageName: 'com.instagram.android', identityKind: 'IG_USERNAME', identityValue: BUSINESS.username, versionName: '1.0.0-syn', loggedIn: null, loggedInCheckedAt: null });
  w.accounts.rows.push(account);
  const flows = createFlowRegistry([{ accountPackage: 'com.instagram.android', flow: createInstagramFlow(data) }]);
  const lease = new DeviceLease({ clock: w.clock, scheduler: w.clock, bootId: 'b' });
  const ui = new UiBackendManager({ appium: sim.appium, raw: new RawAdbUiDriver({ adb: sim.adb, dumpTimeoutMs: 500, callTimeoutMs: 500, pollMs: 1 }), adb: sim.adb, appiumStatus: new FakeAppium(), clock: w.clock, callTimeoutMs: 500 });
  const watch = new AppWatch({ core: w, flows, adb: sim.adb, lease, ui, device: () => ({ id: d.id, serial: sim.serial, ready: true }), resetBaseline: () => undefined, callTimeoutMs: 500, stepTimeoutMs: 200 });
  watch.touch(account.id);
  return { w, sim, account, watch };
}

describe('the active login check reaches the chat list (plan 12; spec §7.5)', () => {
  it('an app that opens on its feed is logged in only once the inbox is reached', async () => {
    const s = await rig();
    await s.w.clock.advance(1_800_001);
    await s.watch.loginTick();
    expect(await s.w.accounts.get(T, s.account.id)).toMatchObject({ loggedIn: true, haltedAt: null });
    expect(s.sim.foreground).toBe('home');
  });

  it('a restriction on the way halts the app; an inbox that cannot be reached proves nothing', async () => {
    const s = await rig();
    s.sim.business.restricted = true;
    await s.w.clock.advance(1_800_001);
    await s.watch.loginTick();
    expect(await s.w.accounts.get(T, s.account.id)).toMatchObject({ haltReason: 'TEMPORARY_BLOCK' });

    const u = await rig({ ...SYN_BUSINESS_DATA, selectors: { ...SYN_BUSINESS_DATA.selectors, directEntry: [] } });
    await u.w.clock.advance(1_800_001);
    await u.watch.loginTick();
    expect(await u.w.accounts.get(T, u.account.id)).toMatchObject({ loggedIn: null, haltedAt: null });
    expect(u.w.journal.rows.find((j) => j.step === 'LOGIN_CHECK')?.code).not.toBe('CHAT_LIST');
  });

  it('two inconclusive checks a minute apart record the app as logged out (no halt); reaching the inbox again clears it', async () => {
    const s = await rig({ ...SYN_BUSINESS_DATA, selectors: { ...SYN_BUSINESS_DATA.selectors, directEntry: [] } });
    await s.w.clock.advance(1_800_001);
    await s.watch.loginTick();
    expect(await s.w.accounts.get(T, s.account.id)).toMatchObject({ loggedIn: null });
    await s.w.clock.advance(60_000);                                       // the next tick re-checks at once
    await s.watch.loginTick();
    expect(await s.w.accounts.get(T, s.account.id)).toMatchObject({ loggedIn: false, haltedAt: null });
    expect(s.w.events.ofType('phone.app-state-changed').map((e) => (e.data as { changes: string[]; loggedIn: boolean | null })))
      .toEqual([{ changes: ['LOGIN'], loggedIn: false }].map((x) => expect.objectContaining(x)));
    const later = await rig();
    await later.w.clock.advance(1_800_001);
    await later.watch.loginTick();
    await later.w.clock.advance(60_000);
    await later.watch.loginTick();                                         // a conclusive check waits 30 idle minutes again
    expect(later.w.journal.rows.filter((j) => j.step === 'LOGIN_CHECK')).toHaveLength(1);
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/application/apps/login-check.spec.ts`
Expected: FAIL — "a restriction on the way …": `Expected: null, Received: true` for `loggedIn` (the feed was taken as a
session); "two inconclusive checks …": `Expected: false, Received: true`.

- [ ] **Step 3: Implement**

`docs/v2/contracts.md` already holds C12-2 (D325, the one login rule of every app): verify it is present —
`grep -n 'LOGIN_MISSES_FOR_LOGGED_OUT' docs/v2/contracts.md` prints two lines, row D325 and the "Restriction and login" bullet of §6.5(e) —
and run `pnpm contracts:check` from `v2/` (exit 0). Nothing is inserted. In
`v2/services/phone/src/application/apps/app-watch.ts`:

```diff
--- a/v2/services/phone/src/application/apps/app-watch.ts
+++ b/v2/services/phone/src/application/apps/app-watch.ts
@@ -24,6 +24,9 @@
 export type AppChange = 'INSTALLED' | 'VERSION' | 'VALIDATED' | 'LOGIN' | 'MUTED' | 'MODE' | 'HALT' | 'HALT_LIFTED';
 
+/** Plan 12 (C12-2): consecutive inconclusive login checks (the chat list not reached) that mean "logged out". */
+export const LOGIN_MISSES_FOR_LOGGED_OUT = 2;
+
 export class AppWatch {
   private readonly touched = new Map<string, number>();                   // appAccountId → monotonic ms of the last use
+  private readonly loginMisses = new Map<string, number>();               // appAccountId → inconclusive checks in a row
   private readonly dialogs = new Map<string, number>();                   // appAccountId → monotonic ms of the unknown dialog
   private security: { deviceId: string; dialogId: string } | null = null;
@@ -166,10 +169,24 @@
         if (!ui.ok) continue;
         const io = createFlowIo({ serial: device.serial, guard: grant, adb: this.d.adb, ui: () => this.d.ui.current(), stepTimeoutMs: this.d.stepTimeoutMs, callTimeoutMs: this.d.callTimeoutMs, data: flow.data });
         await io.launch(flow.packageName);
+        // Plan 12: an app may open on a screen no rule names (Instagram's feed); only reaching the chat list proves a
+        // session. openChatList stops at a login, a restriction or a dialog, which the classification below sees.
+        await flow.openChatList(io);
         const s = await io.screen(flow.data);
+        let conclusive = true;
         if (s.ok && s.value.screenClass === 'LOGIN') await this.halt(account, 'LOGGED_OUT', null);
         else if (s.ok && s.value.screenClass === 'RESTRICTION') await this.halt(account, 'TEMPORARY_BLOCK', null);
-        else if (s.ok) {
+        else if (s.ok && (s.value.screenClass === 'CHAT_LIST' || s.value.screenClass === 'CHAT')) {
           await c.accounts.recordAppState(null, c.tenantId, account.id, { loggedIn: true, loggedInCheckedAt: c.clock.wallNow() });
           if (account.loggedIn !== true) await this.publishAppState({ ...account, loggedIn: true }, ['LOGIN'], null);
+        } else {
+          // Plan 12: the chat list was not reached and no rule names the screen (a login screen that was never
+          // recorded, a popup): check again at the next tick; the second miss in a row is a lost session — recorded,
+          // alarmed through phone.app, never a halt (a halt needs a recognised screen, spec §7.5).
+          const misses = (this.loginMisses.get(account.id) ?? 0) + 1;
+          this.loginMisses.set(account.id, misses);
+          conclusive = misses >= LOGIN_MISSES_FOR_LOGGED_OUT;
+          if (conclusive) {
+            await c.accounts.recordAppState(null, c.tenantId, account.id, { loggedIn: false, loggedInCheckedAt: c.clock.wallNow() });
+            if (account.loggedIn !== false) await this.publishAppState({ ...account, loggedIn: false }, ['LOGIN'], null);
+          }
         }
@@ -179,8 +196,11 @@
           durationMs: null, evidenceId: null, actorKind: 'system', actorId: 'phone:login-check', at: c.clock.wallNow(),
         });
         await io.key('KEYCODE_HOME');
-        this.touch(account.id);
+        if (conclusive) {                                                   // an inconclusive check runs again next tick
+          this.loginMisses.delete(account.id);
+          this.touch(account.id);
+        }
       } finally {
         grant.release();
       }
```

- [ ] **Step 4: Run it and see it pass**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/application/apps`
Expected: `login-check` 3 passed and plan 11's app-watch suites still green (their fixture app classifies its screens, so
no plan 11 check is inconclusive).

- [ ] **Step 5: Commit**

```bash
git add v2/services/phone/src/application/apps/app-watch.ts v2/services/phone/src/application/apps/login-check.spec.ts \
  && git commit -m "feat(v2-phone): prove a session only by reaching the chat list"
```

---

### Task 11: The recorder's deny-by-default sanitiser (Review Focus 3)

**Files:**
- Create: `v2/experiments/phone/src/rec/sanitise-fixture.ts`
- Modify: `v2/libs/test-kit/src/arch/personal-data.ts` (plan 01c Task 9: the masked-word clause of C13-13, owned by this plan, D337)
- Test: `v2/experiments/phone/src/rec/sanitise-fixture.spec.ts`, `v2/libs/test-kit/src/arch/personal-data.masked-words.spec.ts`

**Interfaces:**
- Consumes: nothing beyond Node for the sanitiser (the experiments package of plan 05 is a separate package; it imports no service code); plan 01c Task 9 `findPersonalData(text: string, opts?: { file?: string }): PersonalDataFinding[]` and its private `longTextRuns(text, acrossLines)` in `v2/libs/test-kit/src/arch/personal-data.ts` (contracts §3.8).
- Produces: in the scanner, a run of free text counts toward the 40 word pairs of "long text" only with words that hold a letter other than `x`/`X` (contracts §3.8 "Sanitised device dumps", C13-13's masked-word clause; plan 13 adds only the messaging-id clause); `TOKEN_RE`, `PLACEHOLDERS`, `RealIdentities`, `SanitisePolicy`, `policyFor(ids, approved)`, `maskText(v)`, `replaceIdentities(v, p)`, `freeSegments(v, p)`, `sanitiseLabel(v, p)`, `sanitiseUiXml(xml, p)` (throws on anything but tags), `uiLabelCandidates(xml, p)`, `NOTIFICATION_DUMP_MARKER`, `class Aliases { of(value): string }`, `RawNotificationRecord`, `splitNotificationRecords(dump)`, `recordPackageOf(r)`, `conversationIdsOf(r)`, `sanitiseNotificationRecord(r, p, aliases)`, `sanitiseNotificationRecords(records, p, aliases)`, `sanitiseNotificationDump(dump, pkg, keep, p, aliases)`, `notificationLabelCandidates(records, p)`.

Spec §10.6 and PLAN-RULES 13: a fixture may hold structure, the run's own tokens, the two placeholders and the
wording the operator approved as the app's — nothing else. Every text, content description and hint is masked
(letters → `x`/`X`, digits → `0`, `+`, `.` and other symbols → `*`; spaces and the rest of the ASCII
punctuation kept, so the layout stays), every attribute outside the structural list is
dropped (`tooltip-text`, `error-text`, `pane-title` and any future one), and every conversation id becomes a stable
alias `k<n>`, so the derivation still sees which records belong together. A notification fixture stays parseable by
plan 11's `parseNotificationDump`. Masks use `x`/`X`, which plan 01c's `findPersonalData` treats as masked.

Plan 05's `v2/experiments/phone/src/lib/sanitize.ts` is not reused (D323: this file is the one sanitiser of every
recording). It reduces a notification record to the *shape* of each value (`a`/`A`/`N`) for the decision report, keeps
no app wording and writes no UI dump; a fixture must stay parseable by plan 11's parsers (`parseUiDump`,
`parseNotificationDump`), keep the run's tokens, the placeholders and the approved labels verbatim, and alias
conversation ids consistently across files — none of which `shapeOf`/`sanitizeRecord` do. The experiments keep using
it for their reports.

Rule 13 must also accept what this sanitiser writes. A text value it masks keeps its spaces, so a long chat bubble or
inbox preview becomes a run of masked words — and in the same run of the XML stand the next attribute's name, a
placeholder (`Jeeta Self`) or an approved label. Plan 01c's scanner exempts a run only when *all* its letters are
`x`/`X`, so such a run still counts its masked word pairs as "long text" and `pnpm scan:test-data` would refuse Task
20's fixtures. Contracts §3.8 (C13-13, this plan's clause by D337): a word counts toward the 40 word pairs only when it
holds a letter other than `x`/`X`.

- [ ] **Step 1: Write the failing test**

`v2/experiments/phone/src/rec/sanitise-fixture.spec.ts` (every value invented):

```ts
// v2/experiments/phone/src/rec/sanitise-fixture.spec.ts — the deny-by-default sanitiser. Every input here is invented.
import {
  Aliases, maskText, policyFor, sanitiseLabel, sanitiseNotificationDump, sanitiseUiXml, splitNotificationRecords,
  uiLabelCandidates, notificationLabelCandidates, conversationIdsOf,
} from './sanitise-fixture';

const IDS = { selfUsername: 'kaya.isletme', selfName: 'Kaya İşletme', peerUsername: 'deneme_hesap', peerName: 'Deneme Hesap' };
const TOKEN = 'JRC-0a1b2c3d-04';

describe('sanitise-fixture', () => {
  it('masks letters, digits and symbols but keeps the layout', () => {
    expect(maskText('Ayşe 10:42 🙂!')).toBe('Xxxx 00:00 *!');
  });

  it('a masked phone number or address no longer looks like one to the test-data scan (no "+", no dots)', () => {
    expect(maskText('ayse.kaya@mail.com +90 532 123 45 67, wa.me/905321234567')).toBe('xxxx*xxxx@xxxx*xxx *00 000 000 00 00, xx*xx/000000000000');
  });

  it('keeps tokens and approved wording, replaces identities, masks everything else', () => {
    const p = policyFor(IDS, ['Seen', 'sent a photo.']);
    expect(sanitiseLabel(TOKEN, p)).toBe(TOKEN);
    expect(sanitiseLabel('Seen', p)).toBe('Seen');
    expect(sanitiseLabel('Deneme Hesap sent a photo.', p)).toBe('Jeeta Peer sent a photo.');
    expect(sanitiseLabel('@DENEME_HESAP', p)).toBe('@jeeta-peer');
    expect(sanitiseLabel(`You: ${TOKEN} · 2m`, p)).toBe(`Xxx: ${TOKEN} * 0x`);
    expect(sanitiseLabel('Merhaba, fiyat nedir?', p)).toBe('Xxxxxxx, xxxxx xxxxx?');
  });

  it('a UI dump keeps structure only; unknown attributes are dropped; text-bearing ones are sanitised', () => {
    const p = policyFor(IDS, ['Message...']);
    const raw = [
      "<?xml version='1.0' encoding='UTF-8' standalone='yes' ?>",
      '<hierarchy index="0" class="hierarchy" rotation="0" width="1080" height="2400">',
      '<android.widget.FrameLayout index="0" package="com.example.chat" class="android.widget.FrameLayout" text="" resource-id="" bounds="[0,0][1080,2400]" displayed="true">',
      `<android.widget.TextView index="0" package="com.example.chat" class="android.widget.TextView" text="${TOKEN}" resource-id="com.example.chat:id/msg" bounds="[40,300][600,360]" tooltip-text="Deneme Hesap" />`,
      '<android.widget.TextView index="1" package="com.example.chat" class="android.widget.TextView" text="Deneme Hesap" content-desc="Profil fotoğrafı" resource-id="com.example.chat:id/title" bounds="[0,0][1,1]" />',
      '<android.widget.EditText index="2" package="com.example.chat" class="android.widget.EditText" text="Message..." hint="Message..." error-text="secret" resource-id="com.example.chat:id/compose" focused="true" bounds="[0,2200][900,2300]" />',
      '</android.widget.FrameLayout>',
      '</hierarchy>',
    ].join('\n');
    const out = sanitiseUiXml(raw, p);
    expect(out).toContain(`text="${TOKEN}"`);
    expect(out).toContain('text="Jeeta Peer"');
    expect(out).toContain('content-desc="Xxxxxx xxxxxxxxx"');
    expect(out).toContain('hint="Message..."');
    expect(out).not.toContain('tooltip-text');
    expect(out).not.toContain('error-text');
    expect(out).not.toMatch(/Deneme|deneme|Profil|secret/);
    expect(out).toContain('resource-id="com.example.chat:id/compose" focused="true" bounds="[0,2200][900,2300]"');
    expect(uiLabelCandidates(raw, policyFor(IDS, []))).toEqual(['Profil fotoğrafı', 'Message...']);
  });

  it('refuses a dump with anything but tags', () => {
    expect(() => sanitiseUiXml('<hierarchy>loose text</hierarchy>', policyFor(IDS, []))).toThrow('unexpected content');
  });

  it('a notification dump keeps the kept records of one package, aliases every conversation id, sanitises texts', () => {
    const dump = [
      'Current Notification Manager state:',
      '  Notification List:',
      '    NotificationRecord(0x0abc1234: pkg=com.example.chat user=UserHandle{0} id=7001 tag=thread_99887766 importance=4 key=0|com.example.chat|7001|thread_99887766|10234: Notification(channel=direct_v2 shortcut=x contentView=null vibrate=null))',
      '      uid=10234 userId=0',
      '      shortcut=99887766 found valid? true',
      '      flags=0x18',
      '      when=1790000000000',
      '      category=msg',
      '      android.title=String (Deneme Hesap)',
      `      android.text=String (${TOKEN})`,
      '      android.isGroupConversation=Boolean (false)',
      '      android.selfDisplayName=String (Kaya İşletme)',
      `      [0] Bundle[{sender=Deneme Hesap, text=${TOKEN}`,
      'ikinci satır, time=1790000000000, type=null}]',
      '      contentIntent=PendingIntent{secret}',
      '    NotificationRecord(0x0abc9999: pkg=com.example.other user=UserHandle{0} id=1 tag=null key=0|com.example.other|1|null|10300: Notification(channel=x))',
      '      android.text=String (Başkasının mesajı)',
    ].join('\n');
    const p = policyFor(IDS, []);
    const aliases = new Aliases();
    const { text, kept } = sanitiseNotificationDump(dump, 'com.example.chat', (r) => r.body.some((l) => l.includes(TOKEN)), p, aliases);
    expect(kept).toBe(1);
    expect(text).toContain('Current Notification Manager state:');
    expect(text).toContain('pkg=com.example.chat user=UserHandle{0} id=k1 tag=k2 key=0|com.example.chat|k1|k2|0: Notification(channel=direct_v2))');
    expect(text).toContain('shortcut=k3 found valid? true');
    expect(text).toContain('android.title=String (Jeeta Peer)');
    expect(text).toContain(`android.text=String (${TOKEN})`);
    expect(text).toContain('android.isGroupConversation=Boolean (false)');
    expect(text).toContain('android.selfDisplayName=String (Jeeta Self)');
    expect(text).toContain(`[0] Bundle[{sender=Jeeta Peer, text=${TOKEN}\nxxxxxx xxxxx, time=1790000000000}]`);
    expect(text).not.toMatch(/99887766|7001|secret|Deneme|Kaya|Başka|com\.example\.other/);
    const records = splitNotificationRecords(dump);
    expect(conversationIdsOf(records[0]!)).toEqual(['thread_99887766', '0|com.example.chat|7001|thread_99887766|10234', '99887766']);
    expect(notificationLabelCandidates(records.slice(0, 1), p)).toEqual(['ikinci satır']);
  });
});
```

`v2/libs/test-kit/src/arch/personal-data.masked-words.spec.ts`:

```ts
// v2/libs/test-kit/src/arch/personal-data.masked-words.spec.ts — plan 12 (C13-13's masked-word clause, D337): a run
// the recording sanitiser masked passes rule 13 even when an attribute name, a placeholder or an approved label stands
// in it; the same run with real words does not. Every long value is assembled at run time (rule 13 scans this file).
import { findPersonalData } from './personal-data';

const node = (text: string): string =>
  `<node index="0" text="${text} Seen" resource-id="com.example:id/row_text" class="android.widget.TextView" />`;
const run = (word: string): string => Array.from({ length: 50 }, (_, i) => (i % 10 === 0 ? 'Jeeta Self' : word)).join(' ');

describe('masked words in rule 13 (plan 12, C13-13)', () => {
  it('a masked XML run of more than 500 characters with an attribute name, a placeholder and a label passes', () => {
    const xml = node(run('Xxxxx xxxx'));
    expect(xml.length).toBeGreaterThan(500);
    expect(findPersonalData(xml, { file: 'chat.appium.xml' })).toEqual([]);
  });

  it('the same run with real words is still long text', () => {
    expect(findPersonalData(node(run('siparişim nerede')), { file: 'chat.appium.xml' }).map((f) => f.kind)).toEqual(['long-text']);
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run from `v2/`: `pnpm --filter @jeeta/phone-experiments exec jest --config jest.config.cjs src/rec/sanitise-fixture.spec.ts; pnpm --filter @jeeta/test-kit exec jest --config jest.config.cjs src/arch/personal-data.masked-words.spec.ts`
Expected: FAIL — `Cannot find module './sanitise-fixture'`; then the masked-words suite fails its first test with
`expect(received).toEqual(expected)` — one `long-text` finding `"Jeeta Self Xxxxx xxxx … (568 chars)` (the run from the
opening quote of `text` to the next attribute name `resource-id`); its second test passes already.

- [ ] **Step 3: Implement**

`v2/experiments/phone/src/rec/sanitise-fixture.ts`:

```ts
// v2/experiments/phone/src/rec/sanitise-fixture.ts — turns a raw UI dump or notification dump of the owner's own test
// accounts into a fixture the public repository may hold (spec §10.6; PLAN-RULES 13). Deny by default: every text,
// content description and hint is masked (letters → x/X, digits → 0, other symbols → *) unless it is one of the run's
// own tokens, an identity (replaced by its placeholder) or a segment the operator approved as the app's own wording.
// Every attribute outside the structural allow-list is dropped. Raw input never leaves the machine (runDir raw/).

/** The run's own message texts: `JRC-<run id>-<nn>` (8 hex digits, 2 decimal digits). */
export const TOKEN_RE = /JRC-[0-9a-f]{8}-\d{2}/g;

/** Placeholders of the two accounts of a recording (a hyphen: no Instagram username can contain one). */
export const PLACEHOLDERS = {
  selfUsername: 'jeeta-self', selfName: 'Jeeta Self', peerUsername: 'jeeta-peer', peerName: 'Jeeta Peer',
} as const;
const KEEP_RE = /(JRC-[0-9a-f]{8}-\d{2}|jeeta-self|jeeta-peer|Jeeta Self|Jeeta Peer)/;

export interface RealIdentities { selfUsername: string; selfName: string; peerUsername: string; peerName: string }

export interface SanitisePolicy {
  /** real value → placeholder, longest real value first (a name never half-replaced). */
  identities: ReadonlyArray<{ real: string; placeholder: string }>;
  /** Text segments (trimmed, after identity replacement) the operator approved as the app's own wording. */
  approved: ReadonlySet<string>;
}

const escapeRe = (s: string): string => s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');

export function policyFor(ids: RealIdentities, approved: Iterable<string>): SanitisePolicy {
  const pairs = [
    { real: ids.selfUsername, placeholder: PLACEHOLDERS.selfUsername }, { real: ids.selfName, placeholder: PLACEHOLDERS.selfName },
    { real: ids.peerUsername, placeholder: PLACEHOLDERS.peerUsername }, { real: ids.peerName, placeholder: PLACEHOLDERS.peerName },
  ].filter((p) => p.real.trim() !== '');
  return { identities: pairs.sort((a, b) => b.real.length - a.real.length), approved: new Set(approved) };
}

/** Same length and layout, no content: "Ayşe 10:42 🙂" → "Xxxx 00:00 *". `+` and `.` become `*` too: a masked
 *  "+90 5xx …" or "name@host.tld" (a business profile's bio) must not still look like a phone number or an e-mail
 *  address to plan 01c's `pnpm scan:test-data` (its phone patterns need the `+`, its address pattern the dots). */
export function maskText(value: string): string {
  return [...value].map((ch) => (/\p{Lu}/u.test(ch) ? 'X' : /\p{L}/u.test(ch) ? 'x' : /\p{N}/u.test(ch) ? '0'
    : ch === '+' || ch === '.' ? '*' : /[\s!-/:-@[-`{-~]/u.test(ch) ? ch : '*')).join('');
}

export function replaceIdentities(value: string, p: SanitisePolicy): string {
  let out = value;
  for (const { real, placeholder } of p.identities) out = out.replace(new RegExp(escapeRe(real), 'giu'), placeholder);
  return out;
}

/** The parts of a label that are neither a token nor a placeholder (what the operator may approve). */
export function freeSegments(value: string, p: SanitisePolicy): string[] {
  return replaceIdentities(value, p).split(KEEP_RE).filter((_, i) => i % 2 === 0).map((s) => s.trim()).filter((s) => s !== '');
}

export function sanitiseLabel(value: string, p: SanitisePolicy): string {
  if (value === '') return '';
  return replaceIdentities(value, p).split(KEEP_RE)
    .map((part, i) => (i % 2 === 1 || part.trim() === '' || p.approved.has(part.trim()) ? part : maskText(part))).join('');
}

// ---- UI dumps (uiautomator `<node>` and Appium UiAutomator2 `<android.widget.X>` alike) --------------------------

const KEEP_ATTRS = new Set([
  'index', 'package', 'class', 'resource-id', 'checkable', 'checked', 'clickable', 'enabled', 'focusable', 'focused',
  'scrollable', 'long-clickable', 'password', 'selected', 'bounds', 'displayed', 'rotation', 'width', 'height',
]);
const TEXT_ATTRS = new Set(['text', 'content-desc', 'hint']);
const TAG_RE = /<(\/?)([A-Za-z_][\w.$-]*)((?:\s+[\w:-]+="[^"]*")*)\s*(\/?)>/g;
const ATTR_RE = /\s+([\w:-]+)="([^"]*)"/g;

const decode = (s: string): string => s.replace(/&#(\d+);/g, (_m, n: string) => String.fromCodePoint(Number(n)))
  .replace(/&#x([0-9a-fA-F]+);/g, (_m, n: string) => String.fromCodePoint(parseInt(n, 16)))
  .replace(/&quot;/g, '"').replace(/&apos;/g, "'").replace(/&lt;/g, '<').replace(/&gt;/g, '>').replace(/&amp;/g, '&');
const encode = (s: string): string => s.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;')
  .replace(/\n/g, '&#10;').replace(/\r/g, '&#13;');

function forEachTag(xml: string, visit: (m: RegExpExecArray) => void): void {
  const body = xml.replace(/^\s*<\?xml[^>]*\?>/, '');
  let last = 0;
  for (const m of body.matchAll(TAG_RE)) {
    if (body.slice(last, m.index).trim() !== '') throw new Error(`unexpected content in the dump at offset ${last}`);
    visit(m as RegExpExecArray);
    last = (m.index ?? 0) + m[0].length;
  }
  if (body.slice(last).trim() !== '') throw new Error('unexpected content after the last tag');
}

/** The dump with structural attributes only and every text attribute sanitised. Throws on anything but tags. */
export function sanitiseUiXml(xml: string, p: SanitisePolicy): string {
  const out: string[] = ["<?xml version='1.0' encoding='UTF-8' standalone='yes' ?>"];
  forEachTag(xml, (m) => {
    const [, close, tag, attrs, selfClose] = m;
    if (close === '/') { out.push(`</${tag}>`); return; }
    const kept: string[] = [];
    for (const a of (attrs ?? '').matchAll(ATTR_RE)) {
      const name = a[1] ?? '';
      const value = decode(a[2] ?? '');
      if (KEEP_ATTRS.has(name)) kept.push(` ${name}="${encode(value)}"`);
      else if (TEXT_ATTRS.has(name)) kept.push(` ${name}="${encode(sanitiseLabel(value, p))}"`);
    }
    out.push(`<${tag}${kept.join('')}${selfClose === '/' ? ' /' : ''}>`);
  });
  return out.join('\n');
}

/** Every distinct segment of the dump's texts that sanitising would mask (shown to the operator for approval). */
export function uiLabelCandidates(xml: string, p: SanitisePolicy): string[] {
  const out = new Set<string>();
  forEachTag(xml, (m) => {
    for (const a of (m[3] ?? '').matchAll(ATTR_RE)) {
      if (!TEXT_ATTRS.has(a[1] ?? '')) continue;
      for (const s of freeSegments(decode(a[2] ?? ''), p)) if (!p.approved.has(s)) out.add(s);
    }
  });
  return [...out];
}

// ---- notification dumps (`dumpsys notification --noredact p <family>`) ----------------------------------------------

export const NOTIFICATION_DUMP_MARKER = 'Current Notification Manager state';
const HEADER_RE = /^\s+NotificationRecord\(0x[0-9a-f]+: (.*)$/;
const EXTRA_RE = /^\s*(android\.[\w.]+)=(\w+(?:\[\])?) \(([\s\S]*)\)$/;
const EXTRA_OPEN_RE = /^\s*android\.[\w.]+=\w+(?:\[\])? \(/;
const BUNDLE_RE = /^\s*\[(\d+)\] Bundle\[\{([\s\S]*)\}\]$/;
const BUNDLE_OPEN_RE = /^\s*\[\d+\] Bundle\[\{/;
const KEEP_EXTRA_TYPES = new Set(['Boolean', 'Integer', 'Long', 'Float', 'Double']);

/** Stable aliases for conversation ids within one recording: equal ids stay equal, values never leave the machine. */
export class Aliases {
  private readonly map = new Map<string, string>();
  of(value: string): string {
    if (value === 'null' || value === '') return value;
    let a = this.map.get(value);
    if (a === undefined) { a = `k${this.map.size + 1}`; this.map.set(value, a); }
    return a;
  }
}

export interface RawNotificationRecord { header: string; body: string[] }

/** Records of the dump, with values that continue over several lines regrouped (plan 11 parse-dumpsys rule). */
export function splitNotificationRecords(dump: string): RawNotificationRecord[] {
  const out: RawNotificationRecord[] = [];
  let cur: RawNotificationRecord | null = null;
  for (const line of dump.split('\n')) {
    const last = cur?.body[cur.body.length - 1];
    const open = last !== undefined && ((EXTRA_OPEN_RE.test(last) && !last.endsWith(')')) || (BUNDLE_OPEN_RE.test(last) && !last.endsWith('}]')));
    if (cur && open && last !== undefined) { cur.body[cur.body.length - 1] = `${last}\n${line}`; continue; }
    const h = HEADER_RE.exec(line);
    if (h) { cur = { header: h[1] ?? '', body: [] }; out.push(cur); continue; }
    if (cur && /^ {6,}/.test(line)) { cur.body.push(line); continue; }
    cur = null;
  }
  return out;
}

export const recordPackageOf = (r: RawNotificationRecord): string | null => /^pkg=(\S+)/.exec(r.header)?.[1] ?? null;

/** The raw conversation ids of a record (shortcut, tag, key) — compared on the machine, never written. */
export function conversationIdsOf(r: RawNotificationRecord): string[] {
  const ids = [/ tag=(\S+) /.exec(r.header)?.[1], / key=(\S+?): Notification\(/.exec(r.header)?.[1]];
  for (const l of r.body) ids.push(/^\s*shortcut=(\S+) found valid\?/.exec(l)?.[1]);
  return ids.filter((v): v is string => v !== undefined && v !== 'null' && v !== '');
}

function sanitiseBundle(inner: string, p: SanitisePolicy): string {
  const textAt = inner.search(/(?:^|, )text=/);
  const textStart = textAt < 0 ? -1 : inner.indexOf('text=', textAt) + 'text='.length;
  const ends = textStart < 0 ? [] : ['time', 'type', 'uri'].map((k) => inner.lastIndexOf(`, ${k}=`)).filter((i) => i >= textStart);
  const textEnd = ends.length > 0 ? Math.min(...ends) : inner.length;
  const text = textStart < 0 ? '' : inner.slice(textStart, textEnd);
  const head = textAt < 0 ? inner : inner.slice(0, textAt);
  const sender = /(?:^|, )sender=(.*?)(?=, [a-z_]+=|$)/.exec(head)?.[1] ?? 'null';
  const time = /, time=(\d+)/.exec(inner.slice(textEnd))?.[1] ?? '0';
  return `sender=${sender === 'null' ? 'null' : sanitiseLabel(sender, p)}, text=${sanitiseLabel(text, p)}, time=${time}`;
}

export function sanitiseNotificationRecord(r: RawNotificationRecord, p: SanitisePolicy, aliases: Aliases): string[] {
  const h = r.header;
  const pkg = /^pkg=(\S+)/.exec(h)?.[1] ?? '';
  const user = /user=UserHandle\{(-?\d+)\}/.exec(h)?.[1] ?? '0';
  const id = aliases.of(/ id=(\S+) /.exec(h)?.[1] ?? '');
  const tag = aliases.of(/ tag=(\S+) /.exec(h)?.[1] ?? 'null');
  const keyParts = (/ key=(\S+?): Notification\(/.exec(h)?.[1] ?? '').split('|');
  const key = `${user}|${pkg}|${aliases.of(keyParts[2] ?? '')}|${aliases.of(keyParts[3] ?? 'null')}|0`;
  const channel = /Notification\(channel=([^ )]+)/.exec(h)?.[1] ?? 'null';
  const out = [`  NotificationRecord(0x00000000: pkg=${pkg} user=UserHandle{${user}} id=${id} tag=${tag} key=${key}: Notification(channel=${channel}))`];
  for (const line of r.body) {
    const indent = /^(\s*)/.exec(line)?.[1] ?? '      ';
    const sc = /^\s*shortcut=(\S+) found valid\? (true|false)$/.exec(line);
    if (sc) { out.push(`${indent}shortcut=${aliases.of(sc[1] ?? '')} found valid? ${sc[2] ?? 'false'}`); continue; }
    if (/^\s*(?:flags=0x[0-9a-f]+|when=\d+|category=\S+)$/.test(line)) { out.push(line); continue; }
    const ex = EXTRA_RE.exec(line);
    if (ex) {
      const value = KEEP_EXTRA_TYPES.has(ex[2] ?? '') ? (ex[3] ?? '') : sanitiseLabel(ex[3] ?? '', p);
      out.push(`${indent}${ex[1] ?? ''}=${ex[2] ?? ''} (${value})`);
      continue;
    }
    const bu = BUNDLE_RE.exec(line);
    if (bu) out.push(`${indent}[${bu[1] ?? '0'}] Bundle[{${sanitiseBundle(bu[2] ?? '', p)}}]`);
  }
  return out;
}

/** The fixture text of records already chosen: the dump marker, then each record sanitised. */
export function sanitiseNotificationRecords(records: readonly RawNotificationRecord[], p: SanitisePolicy, aliases: Aliases): string {
  const lines = [`${NOTIFICATION_DUMP_MARKER}:`, '  Notification List:', ...records.flatMap((r) => sanitiseNotificationRecord(r, p, aliases))];
  return `${lines.join('\n')}\n`;
}

/** The fixture text: the dump marker and the kept records of one package, sanitised. */
export function sanitiseNotificationDump(dump: string, packageName: string, keep: (r: RawNotificationRecord) => boolean,
  p: SanitisePolicy, aliases: Aliases): { text: string; kept: number } {
  const records = splitNotificationRecords(dump).filter((r) => recordPackageOf(r) === packageName && keep(r));
  return { text: sanitiseNotificationRecords(records, p, aliases), kept: records.length };
}

/** Segments of the kept records' texts that sanitising would mask (operator approval, like uiLabelCandidates). */
export function notificationLabelCandidates(records: readonly RawNotificationRecord[], p: SanitisePolicy): string[] {
  const out = new Set<string>();
  for (const r of records) {
    for (const line of r.body) {
      const ex = EXTRA_RE.exec(line);
      const values = ex && !KEEP_EXTRA_TYPES.has(ex[2] ?? '') ? [ex[3] ?? ''] : [];
      const bu = BUNDLE_RE.exec(line);
      if (bu) values.push(...(/text=([\s\S]*?)(?:, (?:time|type|uri)=|$)/.exec(bu[2] ?? '')?.slice(1, 2) ?? []));
      for (const v of values) for (const s of freeSegments(v, p)) if (!p.approved.has(s)) out.add(s);
    }
  }
  return [...out];
}
```

`v2/libs/test-kit/src/arch/personal-data.ts` (plan 01c Task 9) — one edit, before → after. In `longTextRuns`, replace

```ts
    if ((m[0].match(WORD_PAIR_RE) ?? []).length < MIN_WORD_PAIRS) continue;
```

with

```ts
    // Contracts §3.8 (C13-13, plan 12): a masked word (only x/X letters, what the recording sanitiser writes) is not
    // natural language — an attribute name, a placeholder or an approved label in the same run no longer makes the
    // masked words count.
    if ((m[0].match(WORD_PAIR_RE) ?? []).filter((w) => /[^xX]/.test(w)).length < MIN_WORD_PAIRS) continue;
```

(If plan 13's Task 1 already made this edit, the line is already the "after" text: leave it.)

- [ ] **Step 4: Run it and see it pass**

Run from `v2/`: `pnpm --filter @jeeta/phone-experiments exec jest --config jest.config.cjs src/rec/sanitise-fixture.spec.ts && pnpm exec tsc -b experiments/phone && pnpm --filter @jeeta/test-kit exec jest --config jest.config.cjs src/arch && pnpm scan:test-data`
Expected: `Tests: 6 passed, 6 total`; exit 0; the test-kit suites pass (plan 01c's `personal-data.spec.ts` unchanged and
green, `2 passed` in `personal-data.masked-words.spec.ts`); the scan prints nothing and exits 0.

- [ ] **Step 5: Commit**

```bash
git add v2/experiments/phone/src/rec/sanitise-fixture.ts v2/experiments/phone/src/rec/sanitise-fixture.spec.ts \
  v2/libs/test-kit/src/arch/personal-data.ts v2/libs/test-kit/src/arch/personal-data.masked-words.spec.ts \
  && git commit -m "feat(v2-phone): add a deny-by-default sanitiser for recorded Instagram dumps; rule 13 accepts masked words"
```

---

### Task 12: The recording session, its catalogue, the `rec-ig` command and the runbook's recording procedure (C12-3, C12-4)

**Files:**
- Create: `v2/experiments/phone/src/rec/catalogue.ts`, `v2/experiments/phone/src/rec/manifest.ts`, `v2/experiments/phone/src/rec/rec-nodes.ts`, `v2/experiments/phone/src/rec/record-instagram.ts`, `v2/experiments/phone/src/rec/record.ts`, `v2/docs/runbooks/instagram-dm.md`
- Modify: `v2/experiments/phone/src/run.ts` (plan 05 Task 25's final version)
- Verify (no edit): `docs/v2/contracts.md` already holds C12-3 (§6.5(b), after the `validated_app_versions` model) and C12-4 (§6.5(i) "Recording sessions and the device lane")
- Test: `v2/experiments/phone/src/rec/record-instagram.spec.ts`

**Interfaces:**
- Consumes: Task 11; plan 05 `lib/device.ts` (`ExpEnv`, `execOut`, `host`, `sleep`), `lib/appium.ts` (`openSession`), `lib/info.ts` (`appVersions`, `deviceInfo`), `lib/notif.ts` (`dumpFamily`), `lib/prompt.ts` (`Operator`), `lib/report.ts` (`newRunId`, `runDir`), `lib/ui.ts` (`rawUiDump`), `lib/gate.ts` (`requireRiskAccepted`).
- Produces: `Role`, `RecordedClass`, `AnchorName`, `NotifCase`, `ExtraCase`, `CaptureStep`, `NotificationStep`, `businessSteps(extra)`, `probeSteps()`, `stepsFor(role, extra)`, `tokenOf(runId, n)`, `parseExtraCases(arg)`; `RecordingManifest` (C12-3), `MANIFEST_SCHEMA = 1`; `RecNode`, `recNodes(xml)`, `describeNode(n)`, `focusedField(nodes, pkg)`, `clickableOf(nodes, pkg)`; `interface RecDevice`, `interface RecOutput`, `RecordOptions`, `recordInstagram(dev, op, out, o): Promise<RecordingManifest>`, `leakChecked(text, ids, file)`; `parseRecArgs(argv)`, `recIg(env, op, argv)`; the CLI `node dist/run.js rec-ig business|probe [--cases …] [--package <pkg>] [--user <n>]`.

How the selectors come into being (spec §7.5 "Sürücüler", plan brief 12): the owner runs this session once per app
version. The recorder never taps: the operator taps, the recorder reads the Appium page source and a `uiautomator
dump` of the same screen (both backends' views), types its own tokens with `setValue` into the field the operator
focused, and asks the operator to point at the controls a flow will tap by the number of a listed node (inbox entry,
requests entry, folders, chat header, Send, accept). Status labels are named by the operator ("the part that never
changes" and what it means). At the end every text segment that would be masked is shown once and the operator
approves only the app's own wording; then everything is sanitised, checked for the two accounts' identities, and
written with `manifest.json`. The raw captures stay in the run directory (0700/0600).

- [ ] **Step 1: Write the failing test**

`v2/experiments/phone/src/rec/record-instagram.spec.ts` (a scripted fake phone and operator; every value invented):

```ts
// v2/experiments/phone/src/rec/record-instagram.spec.ts — the recording session against a scripted fake phone and a
// scripted operator. Every identity, id and text is invented; the test proves none of the "real" identities reaches a
// fixture and that anchors, tokens, status labels and notification cases land in the manifest.
import type { Operator } from '../lib/prompt';
import { businessSteps } from './catalogue';
import { recordInstagram, type RecDevice } from './record-instagram';
import { recNodes } from './rec-nodes';

const PKG = 'com.instagram.lite';
const IDS = { selfUsername: 'deneme_prob', selfName: 'Deneme Prob', peerUsername: 'deneme_isletme', peerName: 'Deneme İşletme' };
const RUN = '0a1b2c3d';
const id = (n: string): string => `${PKG}:id/${n}`;

class FakePhone implements RecDevice {
  screen: 'home' | 'feed' | 'thread' | 'profile' = 'home';
  compose = '';
  peerDraft = '';
  airplane = false;
  messages: Array<{ dir: 'in' | 'out'; text: string; status: string }> = [];
  notifications: string[] = [];

  private node(cls: string, attrs: Record<string, string>, children = ''): string {
    const a = Object.entries({ package: PKG, class: cls, ...attrs }).map(([k, v]) => ` ${k}="${v}"`).join('');
    return children === '' ? `<${cls}${a} />` : `<${cls}${a}>${children}</${cls}>`;
  }
  async pageSource(): Promise<string> {
    const n = (cls: string, attrs: Record<string, string>, children = ''): string => this.node(cls, attrs, children);
    let body = '';
    if (this.screen === 'feed') body = n('android.widget.TextView', { 'resource-id': id('feed_title'), text: 'Bugün kampanya var', clickable: 'false', bounds: '[0,100][1080,200]' });
    if (this.screen === 'profile') body = n('android.widget.TextView', { 'resource-id': id('profile_user'), text: IDS.peerUsername, clickable: 'false', bounds: '[0,300][1080,360]' });
    if (this.screen === 'thread') {
      const rows = this.messages.map((m, i) => n('android.widget.LinearLayout', { 'resource-id': id(m.dir === 'in' ? 'row_in' : 'row_out'), bounds: `[0,${400 + i * 100}][1080,${490 + i * 100}]` },
        n('android.widget.TextView', { 'resource-id': id('bubble'), text: m.text, bounds: m.dir === 'in' ? '[40,400][500,480]' : '[580,400][1040,480]' })
        + (m.status === '' ? '' : n('android.widget.TextView', { 'resource-id': id('status'), text: m.status, bounds: '[900,480][1040,490]' })))).join('');
      body = n('android.view.ViewGroup', { 'resource-id': id('header'), clickable: 'true', bounds: '[0,0][1080,200]' },
        n('android.widget.TextView', { 'resource-id': id('header_title'), text: IDS.peerName, bounds: '[200,40][800,120]' }))
        + n('androidx.recyclerview.widget.RecyclerView', { 'resource-id': id('list'), scrollable: 'true', bounds: '[0,200][1080,2100]' }, rows)
        + n('android.widget.EditText', { 'resource-id': id('compose'), text: this.compose === '' ? 'Message...' : this.compose, focused: 'true', clickable: 'true', bounds: '[0,2200][900,2300]' })
        + n('android.widget.ImageView', { 'resource-id': id('send'), 'content-desc': 'Send', clickable: 'true', bounds: '[900,2200][1080,2300]' });
    }
    return `<?xml version='1.0' encoding='UTF-8' standalone='yes' ?>\n<hierarchy index="0" class="hierarchy" rotation="0" width="1080" height="2400">${n('android.widget.FrameLayout', { bounds: '[0,0][1080,2400]', 'tooltip-text': IDS.selfName }, body)}</hierarchy>`;
  }
  async rawDump(): Promise<string | null> { return (await this.pageSource()).replace(/<(\/?)android\.[\w.]+|<(\/?)androidx\.[\w.]+/g, (_m, a: string | undefined, b: string | undefined) => `<${a ?? b ?? ''}node`); }
  async typeIntoFocused(text: string): Promise<boolean> {
    if (this.screen === 'thread') this.compose = text; else this.peerDraft = text;
    return true;
  }
  async notificationDump(): Promise<string | null> { return ['Current Notification Manager state:', '  Notification List:', ...this.notifications].join('\n'); }
  async openLink(url: string, pkg: string): Promise<boolean> { this.screen = url.endsWith(IDS.peerUsername) && pkg === PKG ? 'thread' : this.screen; return true; }
  async sleep(): Promise<void> { /* the fake is instant */ }

  peerSends(): void {
    const n = this.notifications.length + 1;
    this.messages.push({ dir: 'in', text: this.peerDraft, status: '' });
    this.notifications.push(
      `    NotificationRecord(0x0abc000${n}: pkg=${PKG} user=UserHandle{0} id=4242 tag=dm_998877 importance=4 key=0|${PKG}|4242|dm_998877|10500: Notification(channel=lite_dm shortcut=x))`,
      '      shortcut=998877 found valid? true', `      android.title=String (${IDS.peerName})`, `      android.text=String (${this.peerDraft})`,
      `      [0] Bundle[{sender=${IDS.peerName}, text=${this.peerDraft}, time=179000000000${n}}]`);
    this.peerDraft = '';
  }
}

function fakeOperator(phone: FakePhone): Operator & { said: string[] } {
  const said: string[] = [];
  const pickById = (suffix: string): string => {
    const line = said[said.length - 1]?.split('\n').find((l) => l.includes(`id=${PKG}:id/${suffix} `)) ?? '';
    return (/^\s*(\d+)/.exec(line)?.[1]) ?? '-1';
  };
  return {
    said,
    say: (t) => { said.push(t); },
    async step(instruction) {
      if (instruction.includes('Tap Send in the PEER app')) phone.peerSends();
      if (instruction.startsWith('Open THIS app on its home feed')) phone.screen = 'feed';
      if (instruction.startsWith('Tap the Send control')) { phone.messages.push({ dir: 'out', text: phone.compose, status: 'Sent' }); phone.compose = ''; }
      if (instruction.startsWith('Tap the chat header')) phone.screen = 'profile';
    },
    async ask(q) {
      if (q.startsWith('Optional step')) return 'no';
      if (q.startsWith('Which control is the chat header')) return pickById('header');
      if (q.startsWith('Which control sends')) return pickById('send');
      if (q.startsWith('Which label shows the state')) return String((said[said.length - 1]?.split('\n').findIndex((l) => l.includes('"Sent"')) ?? -1) + 1);
      if (q.startsWith('Type the part of')) return 'Sent';
      if (q.startsWith('What does "Sent"')) return 'sent';
      if (/^"(Sent|Message\.\.\.|Send)" —/.test(q)) return 'yes';
      return 'no';
    },
  };
}

describe('recordInstagram (the probe app)', () => {
  it('records every required step, points anchors at the right nodes and writes only sanitised fixtures', async () => {
    const phone = new FakePhone();
    const op = fakeOperator(phone);
    const raw = new Map<string, string>();
    const fixtures = new Map<string, string>();
    const manifest = await recordInstagram(phone, op, {
      raw: async (n, c) => { raw.set(n, c); }, fixture: async (n, c) => { fixtures.set(n, c); },
    }, { role: 'PROBE', packageName: PKG, userId: 0, versionName: '400.0.0.1.1', extra: [], ids: IDS, runId: RUN, recordedOn: '2026-10-03', device: { model: 'Test', androidVersion: '14' } });

    expect(manifest.captures.map((c) => c.name)).toEqual(['feed', 'thread-link', 'thread-draft', 'thread-outbound', 'profile']);
    expect(manifest.notifications.map((n) => [n.case, n.token])).toEqual([['TEXT', `JRC-${RUN}-01`], ['TEXT_SECOND', `JRC-${RUN}-02`]]);
    const link = manifest.captures.find((c) => c.name === 'thread-link');
    const header = link?.anchors.find((a) => a.name === 'threadHeader');
    expect(header).toMatchObject({ resourceId: id('header'), className: 'android.view.ViewGroup' });
    expect(recNodes(fixtures.get('thread-link.appium.xml') ?? '')[header?.index ?? -1]?.resourceId).toBe(id('header'));
    const draft = manifest.captures.find((c) => c.name === 'thread-draft');
    expect(draft?.anchors).toEqual([expect.objectContaining({ name: 'send', resourceId: id('send') })]);
    expect(recNodes(fixtures.get('thread-draft.appium.xml') ?? '')[draft?.compose?.index ?? -1]?.text).toBe(`JRC-${RUN}-03`);
    expect(manifest.statusLabels).toEqual({ Sent: 'sent' });
    expect(manifest.approvedLabels).toEqual(['Message...', 'Send', 'Sent']);

    const all = [...fixtures.values()].join('\n');
    expect(all).toContain('Jeeta Peer');
    expect(all).toContain(`JRC-${RUN}-02`);
    expect(all).not.toMatch(/deneme|Deneme|kampanya|998877|4242|tooltip/i);
    expect(fixtures.get('notif-text.txt')).toContain('shortcut=k');
    expect([...raw.keys()].every((k) => !fixtures.has(k) || k.endsWith('.xml'))).toBe(true);
    expect(raw.get('feed.appium.xml')).toContain('kampanya');
  });

  it('refuses an account whose display name is its username (the derivation could not tell a name from a username)', async () => {
    const phone = new FakePhone();
    const out = { raw: async () => undefined, fixture: async () => undefined };
    const o = { role: 'PROBE' as const, packageName: PKG, userId: 0, versionName: '400.0.0.1.1', extra: [], runId: RUN, recordedOn: '2026-10-03', device: { model: 'Test', androidVersion: '14' } };
    await expect(recordInstagram(phone, fakeOperator(phone), out, { ...o, ids: { ...IDS, peerName: `@${IDS.peerUsername.toUpperCase()}` } })).rejects.toThrow(/display name/);
    await expect(recordInstagram(phone, fakeOperator(phone), out, { ...o, ids: { ...IDS, selfName: IDS.selfUsername } })).rejects.toThrow(/display name/);
  });
});

describe('the business catalogue (plan 12 Task 12)', () => {
  it('captures and accepts a request before any other notification case, so those arrive as ordinary direct messages', () => {
    const names = businessSteps(['photo']).map((x) => x.name);
    expect(names.slice(0, 5)).toEqual(['notif-request', 'requests', 'request-thread', 'inbox-accepted', 'notif-text']);
    expect(names.indexOf('notif-photo')).toBeLessThan(names.indexOf('notif-text-3'));
    expect(names.indexOf('notif-text-3')).toBeLessThan(names.indexOf('feed'));
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run from `v2/`: `pnpm --filter @jeeta/phone-experiments exec jest --config jest.config.cjs src/rec/record-instagram.spec.ts`
Expected: FAIL — `Cannot find module './record-instagram'`.

- [ ] **Step 3: Implement**

`v2/experiments/phone/src/rec/catalogue.ts`:

```ts
// v2/experiments/phone/src/rec/catalogue.ts — what one recording session of an Instagram app captures, in order
// (spec §7.5 "Sürücüler": selectors are derived from recorded, sanitised dumps of the validated version; plan 12 Task 13
// derives them). Pure data: the session (record-instagram.ts) walks it; derive.ts reads the manifest it produces.

export type Role = 'BUSINESS' | 'PROBE';
/** The screen a capture shows. OTHER: an app screen the flows must never take for another class (the feed). */
export type RecordedClass = 'CHAT' | 'CHAT_LIST' | 'MESSAGE_REQUEST' | 'PROFILE' | 'SETTINGS_SENSITIVE' | 'OTHER';
/** Controls the operator points at (the number of a listed node); taps stay the operator's own. */
export type AnchorName = 'directEntry' | 'requestsEntry' | 'folder' | 'threadHeader' | 'send' | 'acceptButton';
export type NotifCase = 'REQUEST' | 'TEXT' | 'TEXT_SECOND' | 'PHOTO' | 'REACTION' | 'CALL' | 'VOICE' | 'TEXT_LAST';
export type ExtraCase = 'photo' | 'reaction' | 'call' | 'voice';
export const DELIVERY_ANSWERS = ['clock', 'sent', 'delivered', 'read', 'failed'] as const;

export interface CaptureStep {
  kind: 'capture';
  name: string;
  screenClass: RecordedClass;
  optional: boolean;
  /** Only when this earlier optional step was done (the request screens need a pending request). */
  requires: string | null;
  /** Shown to the operator; `{self}`/`{peer}` are the two accounts' usernames, `{token}` the step's token. */
  instruction: string;
  /** TYPE_TOKEN: the recorder types the token into the focused field (setValue) before the capture.
   *  OPEN_LINK: the recorder opens https://ig.me/m/{peer} in this app before the capture. */
  action: 'NONE' | 'TYPE_TOKEN' | 'OPEN_LINK';
  token: { n: number; direction: 'INBOUND' | 'OUTBOUND' } | null;
  /** Tokens sent earlier that must be visible on this capture. */
  shows: ReadonlyArray<{ n: number; direction: 'INBOUND' | 'OUTBOUND' }>;
  pick: readonly AnchorName[];
  askStatus: boolean;
}

export interface NotificationStep {
  kind: 'notification';
  name: string;
  case: NotifCase;
  optional: boolean;
  instruction: string;
  /** The peer types this token (the recorder types it into the peer app's focused field), or null (photo, call, voice). */
  token: number | null;
}

export type Step = CaptureStep | NotificationStep;

const peerSends = (n: number): string =>
  `Open the PEER app, open the chat with {self}, tap its message field and press Enter here: the recorder types token ${n}; then tap Send yourself. Leave THIS app in the background.`;
const cap = (s: Omit<CaptureStep, 'kind' | 'optional' | 'requires' | 'action' | 'token' | 'shows' | 'pick' | 'askStatus'> & Partial<CaptureStep>): CaptureStep => ({
  kind: 'capture', optional: false, requires: null, action: 'NONE', token: null, shows: [], pick: [], askStatus: false, ...s,
});
const notif = (name: string, c: NotifCase, instruction: string, token: number | null, optional = false): NotificationStep =>
  ({ kind: 'notification', name, case: c, optional, instruction, token });

const EXTRA: Record<ExtraCase, NotificationStep> = {
  photo: notif('notif-photo', 'PHOTO', 'In the PEER app, send one photo (any picture of an object, no person) in the same chat.', null),
  reaction: notif('notif-reaction', 'REACTION', 'In the PEER app, long-press the message with token 3 and react to it with the first reaction offered.', null),
  call: notif('notif-call', 'CALL', 'In the PEER app, start an audio call to {self} and hang up after two rings (do not answer it).', null),
  voice: notif('notif-voice', 'VOICE', 'In the PEER app, send a two-second voice message saying "test" in the same chat.', null),
};

/** The business app (com.instagram.android) recorded with the probe account as its peer. The request (when the peer
 *  never wrote before) is captured and accepted FIRST: the later notification cases must arrive as ordinary direct
 *  messages, not as further messages of a pending request — else the derivation would take the request channel for
 *  the direct-message channel and every customer message on the real one would be ignored. */
export function businessSteps(extra: readonly ExtraCase[]): Step[] {
  return [
    notif('notif-request', 'REQUEST', `ONLY if {peer} has never written to {self}: ${peerSends(1)}`, 1, true),
    cap({ name: 'requests', screenClass: 'CHAT_LIST', optional: true, requires: 'notif-request', instruction: 'Open THIS app, go to its direct-message inbox and open its message requests (do not open the request yet).', shows: [{ n: 1, direction: 'INBOUND' }] }),
    cap({ name: 'request-thread', screenClass: 'MESSAGE_REQUEST', optional: true, requires: 'notif-request', instruction: "Tap {peer}'s request. Do NOT accept yet.", pick: ['acceptButton'], shows: [{ n: 1, direction: 'INBOUND' }] }),
    cap({ name: 'inbox-accepted', screenClass: 'CHAT_LIST', optional: true, requires: 'notif-request', instruction: 'Tap the accept control you picked, then go back to the inbox (main view).', shows: [{ n: 1, direction: 'INBOUND' }] }),
    notif('notif-text', 'TEXT', peerSends(2), 2),
    notif('notif-text-2', 'TEXT_SECOND', peerSends(3), 3),
    ...extra.map((e) => EXTRA[e]),
    notif('notif-text-3', 'TEXT_LAST', peerSends(4), 4),
    cap({ name: 'feed', screenClass: 'OTHER', instruction: 'Open THIS app on its home feed (the first tab).', pick: ['directEntry'] }),
    cap({ name: 'inbox', screenClass: 'CHAT_LIST', instruction: 'Tap the direct-messages control you picked: the inbox (do not open a conversation yet).', pick: ['requestsEntry', 'folder'], shows: [] }),
    cap({ name: 'thread-inbound', screenClass: 'CHAT', instruction: "Tap {peer}'s conversation row.", shows: [{ n: 4, direction: 'INBOUND' }], pick: ['threadHeader'] }),
    cap({ name: 'thread-draft', screenClass: 'CHAT', action: 'TYPE_TOKEN', token: { n: 5, direction: 'OUTBOUND' }, instruction: 'Tap the message field of this chat (keyboard open), then press Enter here.', pick: ['send'] }),
    cap({ name: 'thread-outbound', screenClass: 'CHAT', instruction: 'Tap the Send control you picked; wait until the message shows it was sent.', shows: [{ n: 5, direction: 'OUTBOUND' }], askStatus: true }),
    cap({ name: 'thread-seen', screenClass: 'CHAT', optional: true, instruction: "Open the PEER app's chat with {self} for five seconds, then come back to this chat in THIS app.", shows: [{ n: 5, direction: 'OUTBOUND' }], askStatus: true }),
    cap({ name: 'profile', screenClass: 'PROFILE', instruction: 'Tap the chat header you picked: the profile of {peer}.' }),
    cap({ name: 'thread-pending', screenClass: 'CHAT', optional: true, action: 'TYPE_TOKEN', token: { n: 6, direction: 'OUTBOUND' }, instruction: 'Go back to the chat, turn on airplane mode, tap the message field, press Enter here; after the recorder typed, tap Send and press Enter again when the message shows as pending.', askStatus: true }),
    cap({ name: 'settings', screenClass: 'SETTINGS_SENSITIVE', optional: true, instruction: 'Turn airplane mode off. Open this account’s Settings and then its Accounts Center page; do not change anything.' }),
  ];
}

/** The probe app (com.instagram.lite, or the contingency's app) recorded with the business account as its peer. */
export function probeSteps(): Step[] {
  return [
    notif('notif-text', 'TEXT', peerSends(1), 1),
    notif('notif-text-2', 'TEXT_SECOND', peerSends(2), 2),
    cap({ name: 'feed', screenClass: 'OTHER', instruction: 'Open THIS app on its home feed (the first tab).' }),
    cap({ name: 'thread-link', screenClass: 'CHAT', action: 'OPEN_LINK', instruction: 'Press Enter: the recorder opens the chat with {peer} by its ig.me link.', shows: [{ n: 2, direction: 'INBOUND' }], pick: ['threadHeader'] }),
    cap({ name: 'thread-draft', screenClass: 'CHAT', action: 'TYPE_TOKEN', token: { n: 3, direction: 'OUTBOUND' }, instruction: 'Tap the message field of this chat (keyboard open), then press Enter here.', pick: ['send'] }),
    cap({ name: 'thread-outbound', screenClass: 'CHAT', instruction: 'Tap the Send control you picked; wait five seconds.', shows: [{ n: 3, direction: 'OUTBOUND' }], askStatus: true }),
    cap({ name: 'profile', screenClass: 'PROFILE', instruction: 'Tap the chat header you picked: the profile of {peer}.' }),
    cap({ name: 'thread-pending', screenClass: 'CHAT', optional: true, action: 'TYPE_TOKEN', token: { n: 4, direction: 'OUTBOUND' }, instruction: 'Go back to the chat, turn on airplane mode, tap the message field, press Enter here; after the recorder typed, tap Send and press Enter again when the message shows as pending. Then turn airplane mode off.', askStatus: true }),
  ];
}

export const stepsFor = (role: Role, extra: readonly ExtraCase[]): Step[] => (role === 'BUSINESS' ? businessSteps(extra) : probeSteps());

/** `JRC-<run id>-<nn>`: the run's n-th token (the only message text a recording ever sends). */
export const tokenOf = (runId: string, n: number): string => `JRC-${runId}-${String(n).padStart(2, '0')}`;

export function parseExtraCases(arg: string | undefined): ExtraCase[] {
  const all: readonly ExtraCase[] = ['photo', 'reaction', 'call', 'voice'];
  const items = (arg ?? 'photo').split(',').map((s) => s.trim()).filter((s) => s !== '');
  for (const i of items) if (!(all as readonly string[]).includes(i)) throw new Error(`unknown case "${i}" (photo, reaction, call, voice)`);
  return items as ExtraCase[];
}
```

`v2/experiments/phone/src/rec/manifest.ts`:

```ts
// v2/experiments/phone/src/rec/manifest.ts — manifest.json of one recording: what each fixture file shows, which nodes
// the operator pointed at, which notification case each dump holds. Parsed by the phone service's derivation
// (services/phone/test/recorded/manifest.ts, plan 12 Task 13) — the two must stay field-for-field equal.
import type { AnchorName, NotifCase, RecordedClass, Role } from './catalogue';

export const MANIFEST_SCHEMA = 1;
export type Delivery = 'clock' | 'sent' | 'delivered' | 'read' | 'failed';

export interface AnchorRef {
  name: AnchorName;
  /** Node index in the capture's Appium page source (document order below <hierarchy>). */
  index: number;
  /** The node's own attributes at recording time: the derivation checks the index still points at it. */
  resourceId: string; className: string; bounds: string;
}

export interface CaptureEntry {
  name: string;
  screenClass: RecordedClass;
  appium: string;
  uiautomator: string;
  tokens: Array<{ token: string; direction: 'INBOUND' | 'OUTBOUND' }>;
  anchors: AnchorRef[];
  /** The focused text field on this capture (index in the Appium page source), when one was focused. */
  compose: { index: number } | null;
}

export interface NotificationEntry { name: string; case: NotifCase; file: string; token: string | null }

export interface RecordingManifest {
  schema: typeof MANIFEST_SCHEMA;
  packageName: string;
  versionName: string;
  role: Role;
  /** The Android user the app runs in (0; 10 for the work-profile contingency, Task 26). */
  userId: number;
  recordedOn: string;
  device: { model: string; androidVersion: string };
  runId: string;
  captures: CaptureEntry[];
  notifications: NotificationEntry[];
  /** Sanitised status label → delivery, as the operator named them. */
  statusLabels: Record<string, Delivery>;
  /** Every text segment the operator approved as the app's own wording (kept verbatim in the fixtures). */
  approvedLabels: string[];
}
```

`v2/experiments/phone/src/rec/rec-nodes.ts`:

```ts
// v2/experiments/phone/src/rec/rec-nodes.ts — the nodes of a page source in document order (the order plan 11's
// flattenTree visits them), for the operator's pick list and the manifest's anchor references.

export interface RecNode {
  /** Position among the nodes below <hierarchy>, document order: the anchor's `index` in the manifest. */
  index: number;
  className: string; resourceId: string; packageName: string;
  text: string; contentDesc: string; hint: string; bounds: string;
  clickable: boolean; focused: boolean; enabled: boolean;
}

const TAG_RE = /<(\/?)([A-Za-z_][\w.$-]*)((?:\s+[\w:-]+="[^"]*")*)\s*(\/?)>/g;
const ATTR_RE = /\s+([\w:-]+)="([^"]*)"/g;
const decode = (s: string): string => s.replace(/&#(\d+);/g, (_m, n: string) => String.fromCodePoint(Number(n)))
  .replace(/&#x([0-9a-fA-F]+);/g, (_m, n: string) => String.fromCodePoint(parseInt(n, 16)))
  .replace(/&quot;/g, '"').replace(/&apos;/g, "'").replace(/&lt;/g, '<').replace(/&gt;/g, '>').replace(/&amp;/g, '&');

export function recNodes(xml: string): RecNode[] {
  const out: RecNode[] = [];
  for (const m of xml.matchAll(TAG_RE)) {
    if (m[1] === '/' || m[2] === 'hierarchy') continue;
    const a = new Map<string, string>();
    for (const x of (m[3] ?? '').matchAll(ATTR_RE)) a.set(x[1] ?? '', decode(x[2] ?? ''));
    out.push({
      index: out.length, className: a.get('class') ?? (m[2] === 'node' ? '' : (m[2] ?? '')), resourceId: a.get('resource-id') ?? '',
      packageName: a.get('package') ?? '', text: a.get('text') ?? '', contentDesc: a.get('content-desc') ?? '', hint: a.get('hint') ?? '',
      bounds: a.get('bounds') ?? '', clickable: a.get('clickable') === 'true', focused: a.get('focused') === 'true', enabled: a.get('enabled') !== 'false',
    });
  }
  return out;
}

/** One line of the operator's pick list (local terminal only; never written to a file). */
export const describeNode = (n: RecNode): string =>
  `${String(n.index).padStart(4)}  ${n.className.split('.').pop() ?? ''}  id=${n.resourceId || '-'}  label="${n.text || n.contentDesc}"  ${n.bounds}`;

/** The focused text field of the app: the compose field after the operator tapped into it. */
export const focusedField = (nodes: readonly RecNode[], pkg: string): RecNode | null =>
  nodes.find((n) => n.packageName === pkg && n.focused && n.className.endsWith('EditText')) ?? null;

/** The controls the operator may pick: clickable nodes of the app. */
export const clickableOf = (nodes: readonly RecNode[], pkg: string): RecNode[] => nodes.filter((n) => n.packageName === pkg && n.clickable);
```

`v2/experiments/phone/src/rec/record-instagram.ts`:

```ts
// v2/experiments/phone/src/rec/record-instagram.ts — one recording session of an Instagram app on the owner's phone
// (plan 12 Task 12; runbook v2/docs/runbooks/instagram-dm.md §2). The operator does every tap; the recorder only reads
// page sources and notification dumps and types the run's tokens into a focused field. Raw captures stay in the run
// directory (0700/0600); what it returns and writes as fixtures is sanitised (sanitise-fixture.ts) after the operator
// approved the app's own wording.
import type { Operator } from '../lib/prompt';
import { DELIVERY_ANSWERS, stepsFor, tokenOf, type AnchorName, type CaptureStep, type ExtraCase, type NotificationStep, type Role } from './catalogue';
import { MANIFEST_SCHEMA, type AnchorRef, type CaptureEntry, type Delivery, type NotificationEntry, type RecordingManifest } from './manifest';
import { clickableOf, describeNode, focusedField, recNodes, type RecNode } from './rec-nodes';
import {
  Aliases, conversationIdsOf, notificationLabelCandidates, policyFor, recordPackageOf, replaceIdentities, sanitiseLabel,
  sanitiseNotificationRecords, sanitiseUiXml, splitNotificationRecords, uiLabelCandidates, type RawNotificationRecord, type RealIdentities,
} from './sanitise-fixture';

/** The device as the recorder uses it (live: record.ts over adb and one Appium session; tests: a fake). */
export interface RecDevice {
  /** Appium UiAutomator2 page source of the current screen. */
  pageSource(): Promise<string>;
  /** `uiautomator dump` of the same screen (the raw-adb backend's view), or null when it failed twice. */
  rawDump(): Promise<string | null>;
  /** setValue on the focused text field; false when no field is focused. */
  typeIntoFocused(text: string): Promise<boolean>;
  /** `dumpsys notification --noredact p com.instagram`, or null without the dump marker. */
  notificationDump(): Promise<string | null>;
  openLink(url: string, pkg: string): Promise<boolean>;
  sleep(ms: number): Promise<void>;
}

export interface RecOutput {
  /** A raw capture (machine only, 0600). */
  raw(name: string, content: string): Promise<void>;
  /** A sanitised fixture file. */
  fixture(name: string, content: string): Promise<void>;
}

export interface RecordOptions {
  role: Role; packageName: string; userId: number; versionName: string; extra: readonly ExtraCase[];
  ids: RealIdentities; runId: string; recordedOn: string; device: { model: string; androidVersion: string };
  /** How long a notification step waits for its record (default 60 s). */
  notificationWindowMs?: number;
}

const ANCHOR_QUESTION: Record<AnchorName, { q: string; required: boolean; multi: boolean }> = {
  directEntry: { q: 'Which control opens the direct-message inbox', required: true, multi: false },
  requestsEntry: { q: 'Which control opens the message requests', required: false, multi: false },
  folder: { q: 'Which controls switch to the OTHER inbox folders (not the one shown, not requests)', required: false, multi: true },
  threadHeader: { q: "Which control is the chat header that opens the other account's profile", required: true, multi: false },
  send: { q: 'Which control sends the typed message', required: true, multi: false },
  acceptButton: { q: 'Which control accepts the message request', required: false, multi: false },
};

interface RawCapture { step: CaptureStep; appium: string; uiautomator: string; entry: CaptureEntry }
interface RawNotification { step: NotificationStep; records: RawNotificationRecord[]; token: string | null }

const fill = (s: string, o: RecordOptions, token: string | null): string =>
  s.replace(/\{self\}/g, `@${o.ids.selfUsername}`).replace(/\{peer\}/g, `@${o.ids.peerUsername}`).replace(/\{token\}/g, token ?? '');

async function askYes(op: Operator, q: string): Promise<boolean> {
  return (await op.ask(`${q} (yes/no)`)).toLowerCase().startsWith('y');
}

async function pickAnchors(op: Operator, nodes: readonly RecNode[], pkg: string, name: AnchorName): Promise<AnchorRef[]> {
  const spec = ANCHOR_QUESTION[name];
  const choices = clickableOf(nodes, pkg);
  for (;;) {
    op.say(choices.map(describeNode).join('\n'));
    const answer = await op.ask(`${spec.q}? Node number${spec.multi ? 's, comma-separated' : ''}${spec.required ? '' : ' (0 = there is none)'}:`);
    const numbers = answer.split(',').map((x) => Number(x.trim())).filter((n) => Number.isInteger(n));
    if (!spec.required && numbers.length === 1 && numbers[0] === 0) return [];
    const picked = numbers.map((n) => choices.find((c) => c.index === n)).filter((c): c is RecNode => c !== undefined);
    if (picked.length > 0 && picked.length === numbers.length && (spec.multi || picked.length === 1)) {
      return picked.map((c) => ({ name, index: c.index, resourceId: c.resourceId, className: c.className, bounds: c.bounds }));
    }
    op.say('Not a listed number; try again.');
  }
}

async function askStatus(op: Operator, nodes: readonly RecNode[], o: RecordOptions, token: string, tokens: readonly string[],
  statusLabels: Record<string, Delivery>, approved: Set<string>): Promise<void> {
  const labels = [...new Set(nodes.filter((n) => n.packageName === o.packageName).map((n) => n.text || n.contentDesc)
    .filter((l) => l !== '' && !tokens.some((t) => l.includes(t))))];
  op.say(labels.map((l, i) => `${String(i + 1).padStart(4)}  "${l}"`).join('\n'));
  const n = Number(await op.ask(`Which label shows the state of message ${token}? Number (0 = none):`));
  const label = labels[n - 1];
  if (!Number.isInteger(n) || label === undefined) return;
  const fixed = (await op.ask(`Type the part of "${label}" that never changes (no time, no name), exactly as shown:`)).trim();
  if (fixed === '' || !label.startsWith(fixed)) { op.say('That is not the start of the label; this label is not recorded.'); return; }
  let meaning = '';
  while (!(DELIVERY_ANSWERS as readonly string[]).includes(meaning)) {
    meaning = (await op.ask(`What does "${fixed}" say about the message: ${DELIVERY_ANSWERS.join(', ')}?`)).trim().toLowerCase();
  }
  statusLabels[fixed] = meaning as Delivery;
  approved.add(fixed);
}

async function capture(dev: RecDevice, op: Operator, out: RecOutput, o: RecordOptions, step: CaptureStep,
  statusLabels: Record<string, Delivery>, approved: Set<string>): Promise<RawCapture> {
  const typed = step.token === null ? null : tokenOf(o.runId, step.token.n);
  for (let attempt = 1; ; attempt++) {
    await op.step(fill(step.instruction, o, typed));
    if (step.action === 'OPEN_LINK' && !(await dev.openLink(`https://ig.me/m/${encodeURIComponent(o.ids.peerUsername)}`, o.packageName))) {
      op.say('The link did not open; try again.');
      continue;
    }
    if (step.action === 'TYPE_TOKEN' && typed !== null && !(await dev.typeIntoFocused(typed))) {
      op.say('No text field is focused: tap the message field first.');
      continue;
    }
    if (step.action === 'TYPE_TOKEN') await op.step('If the step says so, tap Send now and wait; otherwise just press Enter.');
    await dev.sleep(1_500);
    const appium = await dev.pageSource();
    const uiautomator = await dev.rawDump();
    const nodes = recNodes(appium);
    const expected = [...step.shows.map((s) => tokenOf(o.runId, s.n)), ...(typed === null ? [] : [typed])];
    const missing = expected.filter((t) => !nodes.some((n) => n.text.includes(t)));
    const ownApp = nodes.some((n) => n.packageName === o.packageName);
    if (uiautomator === null || !ownApp || missing.length > 0) {
      op.say(`Capture refused: ${uiautomator === null ? 'the uiautomator dump failed' : !ownApp ? `${o.packageName} is not on screen` : `not visible: ${missing.join(', ')}`}.`);
      if (attempt >= 3) throw new Error(`step ${step.name}: three captures refused; start the session again`);
      continue;
    }
    await out.raw(`${step.name}.appium.xml`, appium);
    await out.raw(`${step.name}.uiautomator.xml`, uiautomator);
    const anchors: AnchorRef[] = [];
    for (const a of step.pick) anchors.push(...(await pickAnchors(op, nodes, o.packageName, a)));
    const all = [...step.shows.map((s) => ({ token: tokenOf(o.runId, s.n), direction: s.direction })), ...(step.token === null || typed === null ? [] : [{ token: typed, direction: step.token.direction }])];
    if (step.askStatus) {
      const last = all.filter((t) => t.direction === 'OUTBOUND').pop();
      if (last !== undefined) await askStatus(op, nodes, o, last.token, all.map((t) => t.token), statusLabels, approved);
    }
    const field = focusedField(nodes, o.packageName);
    return {
      step, appium, uiautomator,
      entry: {
        name: step.name, screenClass: step.screenClass, appium: `${step.name}.appium.xml`, uiautomator: `${step.name}.uiautomator.xml`,
        tokens: all, anchors, compose: field === null ? null : { index: field.index },
      },
    };
  }
}

async function notification(dev: RecDevice, op: Operator, out: RecOutput, o: RecordOptions, step: NotificationStep,
  conversationIds: Set<string>): Promise<RawNotification | null> {
  const token = step.token === null ? null : tokenOf(o.runId, step.token);
  const before = new Map<string, string>();
  for (const r of splitNotificationRecords((await dev.notificationDump()) ?? '')) if (recordPackageOf(r) === o.packageName) before.set(r.header, r.body.join('\n'));
  await op.step(fill(step.instruction, o, token));
  if (token !== null) {
    while (!(await dev.typeIntoFocused(token))) await op.step('No text field is focused in the PEER app: tap its message field, then press Enter.');
    await op.step('Tap Send in the PEER app now, then press Enter.');
  }
  const deadline = o.notificationWindowMs ?? 60_000;
  for (let waited = 0; waited <= deadline; waited += 1_000) {
    const dump = await dev.notificationDump();
    if (dump !== null) {
      const changed = splitNotificationRecords(dump).filter((r) => recordPackageOf(r) === o.packageName && before.get(r.header) !== r.body.join('\n'));
      const mine = changed.filter((r) => (token !== null ? r.body.some((l) => l.includes(token)) : conversationIdsOf(r).some((id) => conversationIds.has(id))));
      if (mine.length > 0) {
        await out.raw(`${step.name}.dump.txt`, dump);
        if (token !== null) for (const r of mine) for (const id of conversationIdsOf(r)) conversationIds.add(id);
        return { step, records: mine, token };
      }
    }
    await dev.sleep(1_000);
  }
  op.say(`No notification record of ${o.packageName} for ${step.name} within ${Math.round(deadline / 1000)} s.`);
  return null;
}

/** Walks the catalogue, asks the operator to approve the app's wording, writes the sanitised fixtures and the manifest. */
export async function recordInstagram(dev: RecDevice, op: Operator, out: RecOutput, o: RecordOptions): Promise<RecordingManifest> {
  // The derivation tells the peer's username from its display name only when the two differ (header title vs username,
  // the notification field that holds the username): an account shown by its username alone cannot be recorded.
  const bare = (v: string): string => v.trim().replace(/^@/, '').toLowerCase();
  for (const [who, username, name] of [['this', o.ids.selfUsername, o.ids.selfName], ['the peer', o.ids.peerUsername, o.ids.peerName]] as const) {
    if (bare(name) === bare(username)) {
      throw new Error(`${who} account's display name equals its username: give the account a display name in its profile (runbook instagram-dm.md §2), then record again`);
    }
  }
  const approved = new Set<string>();
  const statusLabels: Record<string, Delivery> = {};
  const conversationIds = new Set<string>();
  const captures: RawCapture[] = [];
  const notes: RawNotification[] = [];
  const done = new Set<string>();
  for (const step of stepsFor(o.role, o.extra)) {
    if (step.kind === 'capture' && step.requires !== null && !done.has(step.requires)) continue;
    if (step.optional && !(await askYes(op, `Optional step "${step.name}": ${fill(step.instruction, o, null)} Do it now?`))) continue;
    if (step.kind === 'capture') {
      captures.push(await capture(dev, op, out, o, step, statusLabels, approved));
      done.add(step.name);
    } else {
      const n = await notification(dev, op, out, o, step, conversationIds);
      if (n === null && !step.optional) throw new Error(`no notification record for ${step.name}: check D-NOTIF-TEXT-IN-DUMP-IG and that the app is in the background`);
      if (n !== null) { notes.push(n); done.add(step.name); }
    }
  }

  // The operator approves the app's own wording; everything not approved is masked in the fixtures.
  const probe = policyFor(o.ids, approved);
  const candidates = new Set<string>([
    ...captures.flatMap((c) => [...uiLabelCandidates(c.appium, probe), ...uiLabelCandidates(c.uiautomator, probe)]),
    ...notificationLabelCandidates(notes.flatMap((n) => n.records), probe),
  ]);
  op.say(`\n${candidates.size} texts follow. Answer yes ONLY for the app's own wording that every phone shows (a button, a tab, a\n` +
    'state such as "Seen", "sent a photo."). Answer no for anything a person wrote or is called: names, usernames, captions,\n' +
    'messages, bios, numbers. When unsure, answer no: a masked text costs nothing.');
  for (const c of candidates) if (await askYes(op, `"${c}" —`)) approved.add(c);
  const policy = policyFor(o.ids, approved);

  const aliases = new Aliases();
  const notifications: NotificationEntry[] = [];
  for (const n of notes) {
    const text = sanitiseNotificationRecords(n.records, policy, aliases);
    await out.fixture(`${n.step.name}.txt`, leakChecked(text, o.ids, `${n.step.name}.txt`));
    notifications.push({ name: n.step.name, case: n.step.case, file: `${n.step.name}.txt`, token: n.token });
  }
  for (const c of captures) {
    await out.fixture(c.entry.appium, leakChecked(sanitiseUiXml(c.appium, policy), o.ids, c.entry.appium));
    await out.fixture(c.entry.uiautomator, leakChecked(sanitiseUiXml(c.uiautomator, policy), o.ids, c.entry.uiautomator));
  }
  const manifest: RecordingManifest = {
    schema: MANIFEST_SCHEMA, packageName: o.packageName, versionName: o.versionName, role: o.role, userId: o.userId,
    recordedOn: o.recordedOn, device: o.device, runId: o.runId, captures: captures.map((c) => c.entry), notifications,
    statusLabels: Object.fromEntries(Object.entries(statusLabels).map(([k, v]) => [sanitiseLabel(k, policy), v])),
    approvedLabels: [...approved].map((a) => replaceIdentities(a, policy)).sort(),
  };
  await out.fixture('manifest.json', leakChecked(`${JSON.stringify(manifest, null, 2)}\n`, o.ids, 'manifest.json'));
  return manifest;
}

/** Last line of defence: no identity of the two accounts survives in a fixture (case-insensitive). */
export function leakChecked(text: string, ids: RealIdentities, file: string): string {
  const lower = text.toLowerCase();
  for (const v of [ids.selfUsername, ids.selfName, ids.peerUsername, ids.peerName]) {
    if (v.trim() !== '' && lower.includes(v.toLowerCase())) throw new Error(`${file}: an account identity survived sanitising; nothing was written after it`);
  }
  return text;
}
```

`v2/experiments/phone/src/rec/record.ts` (the live device over plan 05's helpers):

```ts
// v2/experiments/phone/src/rec/record.ts — `node dist/run.js rec-ig business|probe [--cases photo,reaction,call,voice]`
// on the machine as jeeta-phone (runbook v2/docs/runbooks/instagram-dm.md §2). Builds the live RecDevice over the
// plan 05 helpers (adb exec-out, one Appium session) and writes the sanitised fixtures under
// <outDir>/rec-ig-<run>/fixtures/<package>/<version>/ for the owner to review and copy into the repository.
import { mkdir, writeFile } from 'node:fs/promises';
import { join } from 'node:path';
import { openSession } from '../lib/appium';
import { execOut, host, sleep, type ExpEnv } from '../lib/device';
import { appVersions, deviceInfo } from '../lib/info';
import { dumpFamily } from '../lib/notif';
import type { Operator } from '../lib/prompt';
import { newRunId, runDir } from '../lib/report';
import { rawUiDump } from '../lib/ui';
import { parseExtraCases, type Role } from './catalogue';
import { recordInstagram, type RecDevice } from './record-instagram';

export interface RecArgs { role: Role; packageName: string; userId: number; cases: string | undefined }

export function parseRecArgs(argv: readonly string[]): RecArgs {
  const [who, ...rest] = argv;
  if (who !== 'business' && who !== 'probe') throw new Error('usage: run.js rec-ig business|probe [--cases photo,reaction,call,voice] [--package <pkg>] [--user <n>]');
  const flag = (name: string): string | undefined => { const i = rest.indexOf(name); return i < 0 ? undefined : rest[i + 1]; };
  const role: Role = who === 'business' ? 'BUSINESS' : 'PROBE';
  const packageName = flag('--package') ?? (role === 'BUSINESS' ? 'com.instagram.android' : 'com.instagram.lite');
  if (!/^com\.instagram\.(android|lite)$/.test(packageName)) throw new Error(`--package must be com.instagram.android or com.instagram.lite, not ${packageName}`);
  const userId = Number(flag('--user') ?? '0');
  if (!Number.isInteger(userId) || userId < 0) throw new Error('--user must be an Android user id (0, or 10 for a work profile)');
  return { role, packageName, userId, cases: flag('--cases') };
}

const need = (k: string): string => {
  const v = process.env[k];
  if (!v) throw new Error(`set ${k} for this run (it is never written to the repository)`);
  return v.trim();
};

export async function recIg(env: ExpEnv, op: Operator, argv: readonly string[]): Promise<void> {
  const a = parseRecArgs(argv);
  const business = { username: need('EXP_BUSINESS_IG_USERNAME').replace(/^@/, ''), name: need('EXP_BUSINESS_IG_NAME') };
  const probe = { username: need('EXP_PROBE_IG_USERNAME').replace(/^@/, ''), name: need('EXP_PROBE_IG_NAME') };
  const [self, peer] = a.role === 'BUSINESS' ? [business, probe] : [probe, business];

  await op.step('Stop the phone service now so nothing else reads or drives the phone: sudo systemctl stop jeeta-phone');
  const active = (await host('systemctl', ['is-active', 'jeeta-phone'])).trim();
  if (active === 'active') throw new Error('jeeta-phone is still running; stop it and start the recording again');

  const versionName = (await appVersions(env, [a.packageName]))[a.packageName];
  if (!versionName) throw new Error(`${a.packageName} is not installed`);
  const info = await deviceInfo(env);
  const runId = newRunId();
  const { dir, raw } = await runDir(env, 'rec-ig', runId);
  const fixtureDir = join(dir, 'fixtures', a.packageName, versionName);
  await mkdir(fixtureDir, { recursive: true, mode: 0o700 });

  const session = await openSession(env);
  const dev: RecDevice = {
    pageSource: () => session.getPageSource(),
    rawDump: () => rawUiDump(env),
    async typeIntoFocused(text) {
      const el = await session.$('//*[@focused="true"]');
      if (!(await el.isExisting())) return false;
      await el.setValue(text);
      return true;
    },
    async notificationDump() { const r = await dumpFamily(env, 'com.instagram'); return r.ok ? r.text : null; },
    async openLink(url, pkg) {
      const r = await execOut(env, ['am', 'start', '--user', String(a.userId), '-W', '-a', 'android.intent.action.VIEW', '-d', url, '-p', pkg], { marker: 'Status: ok', timeoutMs: 20_000 });
      return r.ok;
    },
    sleep,
  };
  try {
    const manifest = await recordInstagram(dev, op, { raw, fixture: (name, content) => writeFile(join(fixtureDir, name), content, { mode: 0o600 }) }, {
      role: a.role, packageName: a.packageName, userId: a.userId, versionName, extra: parseExtraCases(a.cases),
      ids: { selfUsername: self.username, selfName: self.name, peerUsername: peer.username, peerName: peer.name },
      runId, recordedOn: new Date().toISOString().slice(0, 10), device: { model: info.model, androidVersion: info.androidVersion },
    });
    op.say(`\nRecorded ${manifest.captures.length} screens and ${manifest.notifications.length} notification cases of ${a.packageName} ${versionName}.`);
    op.say(`Fixtures: ${fixtureDir}\nRaw captures (never copied): ${join(dir, 'raw')}\nNext: runbook instagram-dm.md §2 step 6 (review, scan, copy).`);
  } finally {
    await session.deleteSession();
    op.say('Start the phone service again: sudo systemctl start jeeta-phone');
  }
}
```

`v2/experiments/phone/src/run.ts`:

```diff
--- a/v2/experiments/phone/src/run.ts
+++ b/v2/experiments/phone/src/run.ts
@@ -1,5 +1,6 @@
 // v2/experiments/phone/src/run.ts
-// `node dist/run.js <exp1|exp2|exp3|exp4|exp5|exp6|exp9|cap> [--newline]` as user jeeta-phone on the machine (runbook).
+// `node dist/run.js <exp1|exp2|exp3|exp4|exp5|exp6|exp9|cap> [--newline]` as user jeeta-phone on the machine (runbook);
+// `node dist/run.js rec-ig business|probe [flags]` records an Instagram app's fixtures (plan 12 Task 12).
 import { expEnv } from './lib/device';
 import { requireRiskAccepted } from './lib/gate';
 import { consoleOperator } from './lib/prompt';
@@ -12,6 +13,7 @@
 import { exp5 } from './exp5-set-value';
 import { exp6 } from './exp6-instagram-lite';
 import { exp9 } from './exp9-power-on';
+import { recIg } from './rec/record';
 
 /** Experiments 2–6 touch the Meta apps: only after the risk acceptance (spec §7.5, §10.3). */
 const GATED = new Set(['exp2', 'exp3', 'exp4', 'exp5', 'exp6']);
@@ -22,6 +24,12 @@
   const op = consoleOperator();
   try {
     if (name && GATED.has(name)) await requireRiskAccepted(env.healthUrl);
+    if (name === 'rec-ig') {
+      // Recording drives the Meta apps: the risk acceptance is read while the phone service still runs (it serves it).
+      await requireRiskAccepted(env.healthUrl);
+      await recIg(env, op, flags);
+      return 0;
+    }
     let report: ExperimentReport;
     if (name === 'exp1') report = await exp1(env, op);
     else if (name === 'exp2') report = await exp2(env, op);
@@ -31,7 +39,7 @@
     else if (name === 'exp6') report = await exp6(env, op);
     else if (name === 'exp9') report = await exp9(env, op);
     else if (name === 'cap') report = await cap(env, op);
-    else { console.log('usage: run.js exp1|exp2|exp3|exp4|exp5|exp6|exp9|cap [--newline]'); return 64; }
+    else { console.log('usage: run.js exp1|exp2|exp3|exp4|exp5|exp6|exp9|cap [--newline] | rec-ig business|probe [--cases photo,reaction,call,voice] [--package <pkg>] [--user <n>]'); return 64; }
     const { dir } = await runDir(env, report.experiment, report.runId);
     console.log(`\n----- paste under "${report.experiment}" in docs/v2/device-experiments.md -----\n${await writeReport(dir, report)}\n-----\nsummary: ${dir}/summary.json (raw captures in ${dir}/raw: review, then delete)`);
     return 0;
```

`docs/v2/contracts.md` already holds C12-3 and C12-4 (D323): verify they are present —
`grep -n 'plan 12 C12-3, the layout of every' docs/v2/contracts.md` prints the paragraph after the
`validated_app_versions` model of §6.5(b) (its
`ts` block's first line is `// v2/experiments/phone/src/rec/manifest.ts`, the same `RecordingManifest` as this task's
`manifest.ts`), and `grep -n 'Recording sessions and the device lane' docs/v2/contracts.md` prints §6.5(i)'s
paragraph — and run `pnpm contracts:check` from `v2/` (exit 0; the manifest block is outside `v2/libs/contracts/src/`,
so nothing is extracted). Nothing is inserted. Create `v2/docs/runbooks/instagram-dm.md` with the first
two sections (Task 24 appends §3–§6):

````markdown
# Instagram DM — the owner's runbook (plan 12)

What plan 12 adds to the phone service and what only you can do: record the two Instagram apps once per app version,
run the fallback drill and the canary, and the manual checks. Every step that touches Instagram needs the risk
acceptance (console → Kurulum → "Meta riskini kabul ediyorum", spec §10.3). Nothing in this runbook writes to a
customer: the only counterparty is your own probe account.

## 1. The experiment gate

On your workstation, in the checkout, after `git pull`:

```bash
cd ~/kds-marketing/v2 && node tools/experiments-gate/check-instagram-experiments.mjs
```

It must exit 0. Each `RUN Task <n>` line names a contingency task of plan 12 that must be done before you record
(§2); `RECORD-CASES` is the `--cases` value of the business recording.

## 2. Recording an Instagram app (once per version of each app)

You need: the phone on the machine with the business account logged in to **Instagram** and the probe account logged in
to **Instagram Lite** (by hand, on the phone); each of the two accounts with a display name ("Name" in its profile)
that differs from its username — the recorder refuses an account shown by its username alone; the device language
English; the risk acceptance; 30 minutes; nobody else writing to either account meanwhile.

1. Build and deploy the experiments package (as in `phone-setup.md` §9):

   ```bash
   cd ~/kds-marketing/v2 && pnpm --filter @jeeta/phone-experiments build
   rm -rf /tmp/jeeta-phone-experiments && pnpm --filter @jeeta/phone-experiments --prod deploy /tmp/jeeta-phone-experiments
   ```

2. Record the business app. Type the four values for this run only (they are never written to a file):

   ```bash
   sudo -u jeeta-phone env EXP_SERIAL=<serial> PATH=/opt/jeeta-phone/node/bin:/usr/bin:/bin \
     EXP_BUSINESS_IG_USERNAME=<business username> EXP_BUSINESS_IG_NAME='<business display name>' \
     EXP_PROBE_IG_USERNAME=<probe username> EXP_PROBE_IG_NAME='<probe display name>' \
     node /tmp/jeeta-phone-experiments/dist/run.js rec-ig business --cases <RECORD-CASES of §1>
   ```

   The recorder first checks the risk acceptance, then asks you to stop the phone service
   (`sudo systemctl stop jeeta-phone`, in a second terminal). Then it walks you through every step: it never taps
   anything itself — you tap; it reads the screen, types its own tokens (`JRC-<run id>-<nn>`) into the field you focused, and asks
   you to point at controls by the number it lists ("Which control sends the typed message?"). Answer the "app's own
   wording" questions at the end strictly: **yes** only for words every phone shows (a button, a tab, "Seen",
   "sent a photo."); **no** for anything a person wrote or is called. A masked text costs nothing.

   The optional request steps work only if the probe account has never written to the business account; the first
   message then arrives as a message request, and the recorder captures the requests folder and the request screen and
   has you accept it before any other message is sent. Without them no accept control is recorded, and **Mesaj
   isteğini kabul et** fails on the phone (journal `ACCEPT_MESSAGE_REQUEST FAILED UI_STEP_FAILED`; the flow's message
   starts `NO_RECORDED_ACCEPT`) until a later version is recorded with a request
   (§5 "A new Instagram version"). To record one: log Instagram Lite into a fresh test account of your own that never
   wrote to the business, set `EXP_PROBE_IG_USERNAME` / `EXP_PROBE_IG_NAME` to it for the business recording only, and
   log the probe account back into Lite before `rec-ig probe`.

3. Record the probe app the same way with `rec-ig probe` (no `--cases`). If Task 26 ran (work profile), do **not**
   record a probe app: the probe uses the business recording.

4. Start the phone service again: `sudo systemctl start jeeta-phone`. The recorder prints the fixture directory
   (`/var/lib/jeeta-phone/experiments/rec-ig-<run>/fixtures/<package>/<version>/`) and the raw directory.

5. Copy the fixtures (never the raw directory) into the checkout and scan them:

   ```bash
   V=<version printed by the recorder>; P=com.instagram.android     # then again with com.instagram.lite
   sudo cp -r /var/lib/jeeta-phone/experiments/rec-ig-<run>/fixtures/$P/$V ~/kds-marketing/v2/services/phone/test/fixtures/$P/
   sudo chown -R "$USER": ~/kds-marketing/v2/services/phone/test/fixtures/$P/$V
   cd ~/kds-marketing/v2 && pnpm scan:test-data services/phone/test/fixtures/$P/$V/*
   grep -rniE '<business username>|<probe username>|<a word of either display name>' services/phone/test/fixtures/$P/$V || echo clean
   ```

   Expected: the scan exits 0 and the grep prints `clean`. Open two `*.appium.xml` files and one `notif-*.txt` and
   read them: you should see only `x`/`X`/`0` masks, `JRC-<run id>-<nn>` tokens, `jeeta-self`/`jeeta-peer`/`Jeeta Self`/
   `Jeeta Peer`, `k1`, `k2` aliases and the wording you approved.

6. Delete the raw captures once the fixtures are committed:
   `sudo rm -rf /var/lib/jeeta-phone/experiments/rec-ig-<run>`.
````

- [ ] **Step 4: Run it and see it pass; build the command**

Run from `v2/`: `pnpm --filter @jeeta/phone-experiments exec jest --config jest.config.cjs src/rec && pnpm exec tsc -b experiments/phone && pnpm --filter @jeeta/phone-experiments build && EXP_SERIAL=emulator-5554 EXP_PHONE_HEALTH_URL=http://127.0.0.1:9/health/ready node experiments/phone/dist/run.js rec-ig business < /dev/null; echo "exit $?"`

Expected: `Tests: 9 passed, 9 total` (sanitiser 6, session 2, catalogue 1); the build exits 0; the command refuses before touching
anything — `the Meta risk acceptance is not recorded (or the phone service is not running): …` — and prints `exit 1`.

- [ ] **Step 5: Commit**

```bash
git add v2/experiments/phone/src/rec v2/experiments/phone/src/run.ts v2/docs/runbooks/instagram-dm.md \
  && git commit -m "feat(v2-phone): add the Instagram recording session and the rec-ig command"
```

---

### Task 13: Deriving the driver data from a recording

**Files:**
- Create: `v2/services/phone/test/recorded/manifest.ts`, `v2/services/phone/test/recorded/derive.ts`, `v2/services/phone/test/recorded/render-data.ts`, `v2/services/phone/test/recorded/synthetic-recording.ts`
- Verify (no edit): `docs/v2/contracts.md` §6.5(e) already holds C12-5 ("The Instagram driver data") and C12-10 (in the "Restriction and login" bullet)
- Test: `v2/services/phone/test/recorded/derive.spec.ts`

**Interfaces:**
- Consumes: Tasks 2–8 (`IgDriverData`, `igDriverDataProblems`, the parsers, `igThreadKeyOf`, `classifyIgMessage`, `createInstagramFlow`); plan 11 Task 2 `parseUiDump`, `flattenTree`, `frameNodes`, `resolveChain`, `centreOf`; Task 6 `parseNotificationDump(text, nowMs)`, `messagesOf`; Task 8 `classifyScreen`; Task 3 `IgPhoneSim.pollNow`.
- Produces: `RecordingManifestSchema` (zod, strict), `RecordingManifest`, `RecordedCapture`, `interface Recording { dir; manifest; read(file) }`, `FIXTURES_ROOT` (honours `RECORDED_FIXTURES_ROOT`), `loadRecording(dir)`, `recordingsOf(pkg, root?)`; `PEER`, `IG_RESTRICTION_TEXTS`, `DeriveCode`, `class DeriveError { code }`, `interface Derived { data: IgDriverData; sendChain: UiSelectorChain }`, `deriveIgData(rec): Derived`; `RECORDED_PACKAGES`, `GENERATED`, `renderDataModule(data, names)`, `renderSelectorsModule(pkg, version, send, names)`; `SYN_RUN`, `synToken(n)`, `dumpOf(records)`, `syntheticBusinessRecording()`, `syntheticProbeRecording()`, `writeRecording(rec, root)`.

The derivation is test code: it runs in the generator (Task 21), never in the service. Chains follow spec §7.5's order
— resource id (when unique), then an approved content description, then (never for the compose field or a header,
whose text is the customer's) an approved text, else the structural path — and each chain must find the same node in
the uiautomator dump and stay unambiguous on every capture of its screen class. Screen rules: for each class, the
resource ids on every capture of it and on no capture of a class tested after it (order `MESSAGE_REQUEST`, `PROFILE`,
`SETTINGS_SENSITIVE`, `CHAT`, `CHAT_LIST`; the feed counts as "after" all). Notification rules: the DM channels, the
request channel when it differs, the record field equal across one conversation's messages
(`D-NOTIF-STABLE-ID-IG`), the field holding the peer's username, and an anchored pattern per recorded app-generated
text (placeholders become `.+`). Anything the recording cannot prove is a `DeriveError` with its code — never a
default. It is tested here on a recording of the simulated apps, whose right answer is known.

- [ ] **Step 1: Write the failing test**

`v2/services/phone/test/recorded/synthetic-recording.ts` (the recording of the simulated apps the spec reads):

```ts
// v2/services/phone/test/recorded/synthetic-recording.ts — a recording of the SIMULATED Instagram apps (ig-sim.ts) in
// exactly the layout a real session writes (manifest.json, <capture>.appium.xml, <capture>.uiautomator.xml,
// notif-*.txt), with the two accounts replaced by the recorder's placeholders. It lets derive.ts be tested on a
// structure whose right answer is known (SYN_BUSINESS_DATA / SYN_PROBE_DATA) before the owner records the real apps.
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { FakeClock } from '@jeeta/kernel';
import type { NotificationRecord } from '@jeeta/contracts';
import { flattenTree, parseUiDump } from '../../src/domain/ui/ui-dump';
import { BUSINESS, PROBE, syn } from '../support/ig-synthetic';
import { IgPhoneSim, type IgAppSim, type IgPeer } from '../support/ig-sim';
import { RecordingManifestSchema, type RecordedCapture, type Recording, type RecordingManifest } from './manifest';

export const SYN_RUN = '0a1b2c3d';
export const synToken = (n: number): string => `JRC-${SYN_RUN}-${String(n).padStart(2, '0')}`;

const anon = (s: string): string => s.split(BUSINESS.username).join('jeeta-self').split(BUSINESS.displayName).join('Jeeta Self')
  .split(PROBE.username).join('jeeta-peer').split(PROBE.displayName).join('Jeeta Peer');

/** A notification record in `dumpsys notification --noredact` form (what parse-dumpsys.ts reads). */
export function dumpOf(records: readonly NotificationRecord[]): string {
  const lines = ['Current Notification Manager state:', '  Notification List:'];
  records.forEach((r, i) => {
    lines.push(`    NotificationRecord(0x0000000${i}: pkg=${r.packageName} user=UserHandle{${r.userId}} id=${i + 1} tag=${r.tag ?? 'null'} key=${r.key}: Notification(channel=${r.channelId ?? 'null'}))`,
      `      shortcut=${r.shortcutId ?? 'null'} found valid? true`, `      when=${r.whenMs ?? 0}`, '      category=msg',
      `      android.title=String (${r.title ?? 'null'})`, `      android.text=String (${r.text ?? 'null'})`,
      `      android.isGroupConversation=Boolean (${String(r.isGroupConversation)})`, `      android.selfDisplayName=String (${r.selfDisplayName ?? 'null'})`,
      ...r.messages.map((m, j) => `      [${j}] Bundle[{sender=${m.sender ?? 'null'}, text=${m.text}, time=${m.timeMs ?? 0}}]`));
  });
  return `${lines.join('\n')}\n`;
}

class Builder {
  readonly files = new Map<string, string>();
  readonly captures: RecordedCapture[] = [];
  readonly notifications: RecordingManifest['notifications'] = [];
  constructor(readonly sim: IgPhoneSim, readonly app: IgAppSim) {}

  notify(name: string, kind: RecordingManifest['notifications'][number]['case'], token: string | null, edit?: (r: NotificationRecord) => NotificationRecord): void {
    const polled = this.sim.pollNow([this.app.pkg]);
    const records = polled.ok ? polled.records.filter((x) => x.packageName === this.app.pkg) : [];
    this.files.set(`${name}.txt`, anon(dumpOf(edit === undefined ? records : records.map(edit))));
    this.notifications.push({ name, case: kind, file: `${name}.txt`, token });
  }

  capture(name: string, screenClass: RecordedCapture['screenClass'], tokens: RecordedCapture['tokens'], anchors: Array<[RecordedCapture['anchors'][number]['name'], string]>, compose: string | null = null): void {
    const xml = anon(this.sim.pageSource());
    const nodes = flattenTree(parseUiDump(xml) ?? { roots: [] });
    const at = (id: string): number => nodes.findIndex((n) => n.resourceId === syn(id));
    const ref = (name: RecordedCapture['anchors'][number]['name'], id: string): RecordedCapture['anchors'][number] => {
      const n = nodes[at(id)];
      if (n === undefined || n.bounds === null) throw new Error(`synthetic capture ${name}: no node ${id}`);
      return { name, index: at(id), resourceId: n.resourceId, className: n.className, bounds: `[${n.bounds.x},${n.bounds.y}][${n.bounds.x + n.bounds.w},${n.bounds.y + n.bounds.h}]` };
    };
    this.files.set(`${name}.appium.xml`, xml);
    this.files.set(`${name}.uiautomator.xml`, xml);
    this.captures.push({ name, screenClass, appium: `${name}.appium.xml`, uiautomator: `${name}.uiautomator.xml`, tokens, anchors: anchors.map(([a, id]) => ref(a, id)), compose: compose === null ? null : { index: at(compose) } });
  }

  recording(role: 'BUSINESS' | 'PROBE', statusLabels: RecordingManifest['statusLabels'], approvedLabels: string[]): Recording {
    const manifest = RecordingManifestSchema.parse({
      schema: 1, packageName: this.app.pkg, versionName: '1.0.0-syn', role, userId: 0, recordedOn: '2026-10-03', device: { model: 'Synthetic', androidVersion: '14' },
      runId: SYN_RUN, captures: this.captures, notifications: this.notifications, statusLabels, approvedLabels,
    });
    return { dir: `synthetic:${this.app.pkg}`, manifest, read: (f) => { const c = this.files.get(f); if (c === undefined) throw new Error(`no synthetic file ${f}`); return c; } };
  }
}

const inbound = (...n: number[]): RecordedCapture['tokens'] => n.map((x) => ({ token: synToken(x), direction: 'INBOUND' as const }));
const outbound = (...n: number[]): RecordedCapture['tokens'] => n.map((x) => ({ token: synToken(x), direction: 'OUTBOUND' as const }));
const APPROVED = ['SYN-Accept', 'SYN-Message...', 'SYN-Requests', 'SYN-Sent', 'SYN-direct', 'SYN-send', 'SYN-sent a photo.'];

/** The business app recorded with the probe account as its peer, in catalogue.ts businessSteps order (the request first,
 *  then the notification cases; the optional inbox-accepted, thread-seen and thread-pending captures skipped). */
export function syntheticBusinessRecording(): Recording {
  const sim = new IgPhoneSim(new FakeClock('2026-10-03T10:00:00.000Z'));
  const app = sim.business;
  const b = new Builder(sim, app);
  const peer: IgPeer = PROBE;
  // The peer's first message arrives as a request: recorded, its screens captured, then accepted (catalogue order).
  sim.receive(app, peer, synToken(1), { request: true });
  b.notify('notif-request', 'REQUEST', synToken(1));
  sim.foreground = app.pkg;
  app.screen = { kind: 'requests' };
  b.capture('requests', 'CHAT_LIST', [], []);
  app.open(peer.username);
  b.capture('request-thread', 'MESSAGE_REQUEST', inbound(1), [['acceptButton', 'accept']]);
  const thread = app.threads.get(peer.username);
  if (thread !== undefined) thread.request = false;
  sim.foreground = 'home';
  sim.receive(app, peer, synToken(2));
  b.notify('notif-text', 'TEXT', synToken(2));
  sim.receive(app, peer, synToken(3));
  b.notify('notif-text-2', 'TEXT_SECOND', synToken(3));
  b.notify('notif-photo', 'PHOTO', null, (r) => ({ ...r, messages: [...r.messages.slice(0, -1), { text: `${PROBE.displayName} SYN-sent a photo.`, timeMs: 1, sender: r.title, senderKey: null }] }));
  sim.receive(app, peer, synToken(4));
  b.notify('notif-text-3', 'TEXT_LAST', synToken(4));
  sim.foreground = app.pkg;
  app.screen = { kind: 'feed' };
  b.capture('feed', 'OTHER', [], [['directEntry', 'direct']]);
  app.screen = { kind: 'inbox' };
  b.capture('inbox', 'CHAT_LIST', [], [['requestsEntry', 'requests_entry']]);
  app.open(peer.username);
  b.capture('thread-inbound', 'CHAT', inbound(2, 3, 4), [['threadHeader', 'header']]);
  app.compose = synToken(5);
  b.capture('thread-draft', 'CHAT', [...inbound(4), ...outbound(5)], [['send', 'send']], 'compose');
  const tree = parseUiDump(sim.pageSource());
  const send = tree === null ? undefined : flattenTree(tree).find((n) => n.resourceId === syn('send'));
  if (send !== undefined) sim.tapNode(send);
  b.capture('thread-outbound', 'CHAT', outbound(5), []);
  app.screen = { kind: 'profile', peer: peer.username };
  b.capture('profile', 'PROFILE', [], []);
  app.screen = { kind: 'settings' };
  b.capture('settings', 'SETTINGS_SENSITIVE', [], []);
  return b.recording('BUSINESS', { 'SYN-Sent': 'sent' }, APPROVED);
}

/** The probe app recorded with the business account as its peer (catalogue.ts probeSteps). */
export function syntheticProbeRecording(): Recording {
  const sim = new IgPhoneSim(new FakeClock('2026-10-03T10:00:00.000Z'));
  const app = sim.probe;
  const b = new Builder(sim, app);
  // In the probe recording the business account is the peer: swap the placeholders' roles.
  const swap = (s: string): string => s.split('jeeta-peer').join('\u0000').split('jeeta-self').join('jeeta-peer').split('\u0000').join('jeeta-self')
    .split('Jeeta Peer').join('\u0001').split('Jeeta Self').join('Jeeta Peer').split('\u0001').join('Jeeta Self');
  sim.receive(app, BUSINESS, synToken(1));
  b.notify('notif-text', 'TEXT', synToken(1));
  sim.receive(app, BUSINESS, synToken(2));
  b.notify('notif-text-2', 'TEXT_SECOND', synToken(2));
  sim.foreground = app.pkg;
  app.screen = { kind: 'feed' };
  b.capture('feed', 'OTHER', [], []);
  sim.openLink(app.pkg, `https://ig.me/m/${BUSINESS.username}`);
  b.capture('thread-link', 'CHAT', inbound(1, 2), [['threadHeader', 'header']]);
  app.compose = synToken(3);
  b.capture('thread-draft', 'CHAT', outbound(3), [['send', 'send']], 'compose');
  const tree = parseUiDump(sim.pageSource());
  const send = tree === null ? undefined : flattenTree(tree).find((n) => n.resourceId === syn('send'));
  if (send !== undefined) sim.tapNode(send);
  b.capture('thread-outbound', 'CHAT', outbound(3), []);
  app.screen = { kind: 'profile', peer: BUSINESS.username };
  b.capture('profile', 'PROFILE', [], []);
  for (const [k, v] of b.files) b.files.set(k, swap(v));
  return b.recording('PROBE', {}, APPROVED);
}

/** Writes a recording in the layout the recorder produces: <root>/<package>/<version>/ (the generator's own tests). */
export function writeRecording(rec: Recording, root: string): string {
  const dir = join(root, rec.manifest.packageName, rec.manifest.versionName);
  mkdirSync(dir, { recursive: true });
  const files = [...rec.manifest.captures.flatMap((c) => [c.appium, c.uiautomator]), ...rec.manifest.notifications.map((n) => n.file)];
  for (const f of files) writeFileSync(join(dir, f), rec.read(f));
  writeFileSync(join(dir, 'manifest.json'), `${JSON.stringify(rec.manifest, null, 2)}\n`);
  return dir;
}
```

`v2/services/phone/test/recorded/manifest.ts` (the strict parser of C12-3; the synthetic recording validates against it):

```ts
// v2/services/phone/test/recorded/manifest.ts — the manifest.json a recording session writes (v2/experiments/phone/src/
// rec/manifest.ts, plan 12 Task 12), parsed strictly: a field the recorder did not write fails here, loudly.
import { existsSync, readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { z } from 'zod';

const CLASSES = ['CHAT', 'CHAT_LIST', 'MESSAGE_REQUEST', 'PROFILE', 'SETTINGS_SENSITIVE', 'OTHER'] as const;
const ANCHORS = ['directEntry', 'requestsEntry', 'folder', 'threadHeader', 'send', 'acceptButton'] as const;
const CASES = ['REQUEST', 'TEXT', 'TEXT_SECOND', 'PHOTO', 'REACTION', 'CALL', 'VOICE', 'TEXT_LAST'] as const;
const DELIVERY = ['clock', 'sent', 'delivered', 'read', 'failed'] as const;
const TOKEN = z.string().regex(/^JRC-[0-9a-f]{8}-\d{2}$/);

export const RecordingManifestSchema = z.strictObject({
  schema: z.literal(1),
  packageName: z.string().regex(/^com\.instagram\.(android|lite)$/),
  versionName: z.string().regex(/^[A-Za-z0-9._-]+$/),
  role: z.enum(['BUSINESS', 'PROBE']),
  userId: z.number().int().min(0),
  recordedOn: z.string().regex(/^\d{4}-\d{2}-\d{2}$/),
  device: z.strictObject({ model: z.string(), androidVersion: z.string() }),
  runId: z.string().regex(/^[0-9a-f]{8}$/),
  captures: z.array(z.strictObject({
    name: z.string().regex(/^[a-z0-9-]+$/),
    screenClass: z.enum(CLASSES),
    appium: z.string(),
    uiautomator: z.string(),
    tokens: z.array(z.strictObject({ token: TOKEN, direction: z.enum(['INBOUND', 'OUTBOUND']) })),
    anchors: z.array(z.strictObject({ name: z.enum(ANCHORS), index: z.number().int().min(0), resourceId: z.string(), className: z.string(), bounds: z.string() })),
    compose: z.strictObject({ index: z.number().int().min(0) }).nullable(),
  })).min(1),
  notifications: z.array(z.strictObject({ name: z.string(), case: z.enum(CASES), file: z.string(), token: TOKEN.nullable() })),
  statusLabels: z.record(z.string(), z.enum(DELIVERY)),
  approvedLabels: z.array(z.string()),
});
export type RecordingManifest = z.infer<typeof RecordingManifestSchema>;
export type RecordedCapture = RecordingManifest['captures'][number];

/** A recording as derivation reads it: its manifest and its files (on disk, or in memory for the synthetic one). */
export interface Recording { dir: string; manifest: RecordingManifest; read(file: string): string }

/** test/fixtures; RECORDED_FIXTURES_ROOT points the generator and the conformance suite elsewhere (their own tests). */
export const FIXTURES_ROOT = process.env['RECORDED_FIXTURES_ROOT'] ?? join(__dirname, '..', 'fixtures');

export function loadRecording(dir: string): Recording {
  const manifest = RecordingManifestSchema.parse(JSON.parse(readFileSync(join(dir, 'manifest.json'), 'utf8')));
  return { dir, manifest, read: (file) => readFileSync(join(dir, file), 'utf8') };
}

/** Every recorded version of a package (test/fixtures/<package>/<version>/manifest.json), oldest recording first. */
export function recordingsOf(packageName: string, root = FIXTURES_ROOT): Recording[] {
  const base = join(root, packageName);
  if (!existsSync(base)) return [];
  return readdirSync(base).filter((v) => existsSync(join(base, v, 'manifest.json'))).map((v) => loadRecording(join(base, v)))
    .sort((a, b) => a.manifest.recordedOn.localeCompare(b.manifest.recordedOn) || a.manifest.versionName.localeCompare(b.manifest.versionName));
}
```

`v2/services/phone/test/recorded/derive.spec.ts`:

```ts
// v2/services/phone/test/recorded/derive.spec.ts — derivation on a recording of the SIMULATED apps, whose right answer
// is known; then the flow runs on the simulated phone with nothing but the derived data.
import { FakeClock } from '@jeeta/kernel';
import type { LeaseGuard } from '@jeeta/contracts';
import { createFlowIo } from '../../src/application/flows/flow-io';
import { createInstagramFlow } from '../../src/application/flows/com.instagram.android/instagram.flow';
import { classifyIgMessage, igThreadKeyOf } from '../../src/domain/apps/instagram-family/notification';
import { classifyScreen } from '../../src/domain/screens/classify-screen';
import { parseNotificationDump } from '../../src/domain/notifications/parse-dumpsys';
import { CUSTOMER_IG, syn } from '../support/ig-synthetic';
import { IgPhoneSim } from '../support/ig-sim';
import { deriveIgData, DeriveError } from './derive';
import type { Recording } from './manifest';
import { GENERATED, renderDataModule, renderSelectorsModule } from './render-data';
import { synToken, syntheticBusinessRecording, syntheticProbeRecording } from './synthetic-recording';

const id = (n: string) => [{ strategy: 'resource-id' as const, value: syn(n) }];
const live = (): LeaseGuard => ({ token: 't:1', signal: new AbortController().signal, isCurrent: () => true });

/** The same recording with one file or the manifest changed. */
function altered(rec: Recording, edit: { file?: (name: string, text: string) => string; manifest?: (m: Recording['manifest']) => Recording['manifest'] }): Recording {
  const manifest = edit.manifest === undefined ? rec.manifest : edit.manifest(structuredClone(rec.manifest));
  return { ...rec, manifest, read: (f) => (edit.file === undefined ? rec.read(f) : edit.file(f, rec.read(f))) };
}
function codeOf(f: () => unknown): string {
  try { f(); return 'no error'; } catch (e) { return e instanceof DeriveError ? e.code : String(e); }
}

describe('deriveIgData — the business app', () => {
  const rec = syntheticBusinessRecording();
  const { data, sendChain } = deriveIgData(rec);

  it('finds every selector from the recording alone: resource ids first, approved wording as the fallback', () => {
    expect(data.selectors['composeField']).toEqual(id('compose'));
    expect(data.selectors['messageList']).toEqual(id('thread_list'));
    expect(data.selectors['headerTitle']).toEqual(id('header_title'));
    expect(data.selectors['headerUsername']).toEqual(id('header_username'));
    expect(data.selectors['threadHeader']).toEqual(id('header'));
    expect(data.selectors['profileUsername']).toEqual(id('profile_username'));
    expect(data.selectors['directEntry']).toEqual([...id('direct'), { strategy: 'content-desc', value: 'SYN-direct' }]);
    expect(data.selectors['requestsEntry']).toEqual([...id('requests_entry'), { strategy: 'text', value: 'SYN-Requests' }]);
    expect(data.selectors['acceptButton']).toEqual([...id('accept'), { strategy: 'text', value: 'SYN-Accept' }]);
    expect(sendChain).toEqual([...id('send'), { strategy: 'content-desc', value: 'SYN-send' }]);
    expect('sendButton' in data.selectors).toBe(false);
  });

  it('derives the list containers, the direction rule, the inbox row and the compose hint', () => {
    expect(data.messageListContainerIds).toEqual([syn('thread_list'), syn('inbox_list')]);
    expect(data.chatPaneResourceId).toBe(syn('thread_list'));
    expect(data.ig.direction).toEqual({ kind: 'row-signature', inbound: { resourceId: syn('row_in'), className: 'android.widget.LinearLayout' }, outbound: { resourceId: syn('row_out'), className: 'android.widget.LinearLayout' } });
    expect(data.ig.inbox).toEqual({
      list: { resourceId: syn('inbox_list'), className: 'androidx.recyclerview.widget.RecyclerView' }, row: { resourceId: syn('row'), className: 'android.view.ViewGroup' },
      title: { resourceId: syn('row_title'), className: 'android.widget.TextView' }, preview: { resourceId: syn('row_preview'), className: 'android.widget.TextView' }, time: null,
    });
    expect(data.ig.composeEmptyTexts).toEqual(['SYN-Message...']);
    expect(data.ig.statusLabels).toEqual({ 'SYN-Sent': 'sent' });
    expect(data.ig.sentWhenNoPendingIndicator).toBe(false);
  });

  it('screen rules come from resource ids no later class shows; every capture classifies as recorded', () => {
    expect(data.screens.map((s) => s.screenClass)).toEqual(['MESSAGE_REQUEST', 'PROFILE', 'SETTINGS_SENSITIVE', 'CHAT', 'CHAT_LIST']);
    for (const c of rec.manifest.captures) {
      const expected = c.screenClass === 'OTHER' ? 'UNKNOWN' : c.screenClass;
      expect([c.name, classifyScreen(rec.read(c.appium), data).screenClass]).toEqual([c.name, expected]);
    }
  });

  it('notification rules: the DM channel, the stable shortcut, the username in the title, the photo pattern', () => {
    expect(data.ig.notification).toEqual({
      dmChannelIds: ['syn_dm'], requestChannelIds: ['syn_request'], keyField: 'shortcut', identityField: 'title', textPrefixedWithTitle: false,
      patterns: [{ kind: 'MEDIA', mediaKind: 'image', regex: '^.+ SYN-sent a photo\\.$' }],
    });
    const [record] = parseNotificationDump(rec.read('notif-photo.txt'), 0) ?? [];
    if (record === undefined) throw new Error('no record');
    expect(igThreadKeyOf(record, data)).toMatchObject({ conversationKey: 'ig:syn-th-jeeta-peer', identity: { kind: 'IG_USERNAME', value: 'jeeta-peer' } });
    const last = record.messages[record.messages.length - 1];
    expect(last && classifyIgMessage({ ...last, own: false } as never, record, data)).toMatchObject({ kind: 'MEDIA', media: { kind: 'image', caption: null } });
  });

  it('the flow drives the simulated app with nothing but the derived data', async () => {
    const sim = new IgPhoneSim(new FakeClock('2026-10-03T10:00:00.000Z'));
    await sim.appium.ensureSession(sim.serial);
    const io = createFlowIo({ serial: sim.serial, guard: live(), adb: sim.adb, ui: () => sim.appium, stepTimeoutMs: 200, callTimeoutMs: 500, data });
    sim.receive(sim.business, CUSTOMER_IG, 'Fiyat nedir?');
    const flow = createInstagramFlow(data);
    const customer = { kind: 'IG_USERNAME' as const, value: CUSTOMER_IG.username };
    expect(await flow.openForReply(io, { recipient: customer, text: 'x', conversationKey: 'ig:k', title: CUSTOMER_IG.displayName, lastInboundText: 'Fiyat nedir?' })).toEqual({ ok: true, value: undefined });
    const src = await io.ui().pageSource();
    expect(src.ok && flow.parseThread(src.value)?.identity).toEqual(customer);
  });

  it('renders the two generated modules', () => {
    const names = GENERATED['com.instagram.android'];
    const mod = renderDataModule(data, names);
    expect(mod).toContain("import type { IgDriverData } from '../instagram-family/ig-data';");
    expect(JSON.parse(mod.slice(mod.indexOf('= ') + 2, mod.lastIndexOf(';')))).toEqual(data);
    const sel = renderSelectorsModule(data.packageName, data.versionName, sendChain, names);
    expect(sel).toContain(`export const INSTAGRAM_PACKAGE = '${data.packageName}';`);
    expect(sel).toContain('export const SEND_BUTTON_INSTAGRAM: UiSelectorChain = [');
  });

  it('refuses what the recording cannot prove', () => {
    expect(codeOf(() => deriveIgData(altered(rec, { file: (_f, t) => t.split(`resource-id="${syn('thread_list')}"`).join('resource-id=""') })))).toBe('DERIVE_LIST_WITHOUT_ID');
    expect(codeOf(() => deriveIgData(altered(rec, { manifest: (m) => { const a = m.captures.find((c) => c.name === 'thread-draft')?.anchors[0]; if (a) a.index -= 1; return m; } })))).toBe('DERIVE_ANCHOR_MISMATCH');
    expect(codeOf(() => deriveIgData(altered(rec, { manifest: (m) => ({ ...m, approvedLabels: m.approvedLabels.filter((l) => l !== 'SYN-Message...') }) })))).toBe('DERIVE_COMPOSE_HINT_NOT_APPROVED');
    expect(codeOf(() => deriveIgData(altered(rec, { file: (f, t) => (f === 'notif-text-2.txt' ? t.replace('syn-th-jeeta-peer', 'syn-th-other').replace(/key=\S+:/, 'key=0|x|9|null|1:') : t) })))).toBe('DERIVE_NO_STABLE_KEY');
    expect(codeOf(() => deriveIgData(altered(rec, { manifest: (m) => ({ ...m, approvedLabels: m.approvedLabels.filter((l) => l !== 'SYN-sent a photo.') }) })))).toBe('DERIVE_PATTERN_NOT_APPROVED');
    expect(codeOf(() => deriveIgData(altered(rec, { manifest: (m) => ({ ...m, statusLabels: { 'SYN-Seen': 'read' } }) })))).toBe('DERIVE_STATUS_UNSEEN');
  });

  it('a requests folder drawn in its own list is a message-list container too (its previews are customer text)', () => {
    const own = altered(rec, { file: (f, t) => (f.startsWith('requests.') ? t.split(syn('inbox_list')).join(syn('requests_list')) : t) });
    expect(deriveIgData(own).data.messageListContainerIds).toEqual([syn('thread_list'), syn('inbox_list'), syn('requests_list')]);
    expect(deriveIgData(own).data.ig.inbox?.list.resourceId).toBe(syn('inbox_list'));
  });

  it('a customer quoting the restriction wording inside the list never makes the screen a restriction (C11-5)', () => {
    const src = rec.read('thread-inbound.appium.xml').replace(synToken(3), 'Try Again Later');
    expect(classifyScreen(src, data).screenClass).toBe('CHAT');
    expect(classifyScreen(rec.read('feed.appium.xml').replace('SYN-Feed', 'Try Again Later'), data).screenClass).toBe('RESTRICTION');
  });
});

describe('deriveIgData — the probe app', () => {
  it('no inbox, the username from the profile, and a sent message is any settled bubble', () => {
    const { data, sendChain } = deriveIgData(syntheticProbeRecording());
    expect(data.ig.role).toBe('PROBE');
    expect(data.ig.inbox).toBeNull();
    expect(data.selectors['headerUsername']).toBeUndefined();
    expect(data.selectors['threadHeader']).toEqual(id('header'));
    expect(data.selectors['profileUsername']).toEqual(id('profile_username'));
    expect(data.ig.sentWhenNoPendingIndicator).toBe(true);
    expect(data.messageListContainerIds).toEqual([syn('thread_list')]);
    expect(sendChain[0]).toEqual(id('send')[0]);
    expect(data.screens.map((s) => s.screenClass)).toEqual(['PROFILE', 'CHAT']);
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs test/recorded/derive.spec.ts`
Expected: FAIL — `Cannot find module './derive' from 'test/recorded/derive.spec.ts'`.

- [ ] **Step 3: Implement**

`v2/services/phone/test/recorded/derive.ts`:

```ts
// v2/services/phone/test/recorded/derive.ts — recorded, sanitised fixtures → IgDriverData + the Send chain (spec §7.5
// "Sürücüler": selector chains resource id → content description → text → structural, derived from recorded dumps of
// the validated version). Nothing here knows an Instagram id or label: every value comes out of the recording, and
// every rule the derivation cannot prove from it is a DeriveError naming what is missing.
import type { UiSelector, UiSelectorChain } from '@jeeta/contracts';
import type { DialogRule, ScreenRule } from '../../src/domain/apps/driver-data';
import type { IgDirectionRule, IgDriverData, IgNotificationPattern, NodeSignature } from '../../src/domain/apps/instagram-family/ig-data';
import { igDriverDataProblems } from '../../src/domain/apps/instagram-family/ig-data';
import { labelOf, normaliseUsername } from '../../src/domain/apps/instagram-family/ig-tree';
import type { BubbleDelivery } from '../../src/domain/apps/thread-queue';
import { parseNotificationDump } from '../../src/domain/notifications/parse-dumpsys';
import { centreOf, flattenTree, frameNodes, parseUiDump, resolveChain, type UiNode, type UiTree } from '../../src/domain/ui/ui-dump';
import type { RecordedCapture, Recording } from './manifest';

/** The placeholders the recorder wrote for the two accounts (v2/experiments/phone/src/rec/sanitise-fixture.ts). */
export const PEER = { username: 'jeeta-peer', name: 'Jeeta Peer' } as const;
const PLACEHOLDER_RE = /(jeeta-self|jeeta-peer|Jeeta Self|Jeeta Peer)/;

/** Spec §7.5 "Kısıtlama ekranı": the restriction wording cannot be recorded on purpose (it needs a restricted account).
 *  Seeded from the research notes (E23, UNVERIFIED leads); the classifier matches them case-insensitively as substrings
 *  of frame texts only, so a customer quoting them inside the message list never halts the app. */
export const IG_RESTRICTION_TEXTS: readonly string[] = ['Try Again Later', 'We limit how often you can do certain things'];

export type DeriveCode =
  | 'DERIVE_ANCHOR_MISMATCH' | 'DERIVE_ANCHOR_MISSING' | 'DERIVE_CHAIN' | 'DERIVE_NO_COMPOSE' | 'DERIVE_COMPOSE_HINT_NOT_APPROVED'
  | 'DERIVE_LIST_WITHOUT_ID' | 'DERIVE_LIST_INCONSISTENT' | 'DERIVE_BUBBLE_INCONSISTENT' | 'DERIVE_NO_DIRECTION_RULE'
  | 'DERIVE_STATUS_UNSEEN' | 'DERIVE_NO_HEADER_TITLE' | 'DERIVE_NO_PROFILE_USERNAME' | 'DERIVE_INBOX_WITHOUT_ROW'
  | 'DERIVE_NO_SCREEN_RULE' | 'DERIVE_NO_DM_RECORD' | 'DERIVE_NO_STABLE_KEY' | 'DERIVE_PATTERN_NOT_APPROVED' | 'DERIVE_PROBLEMS';

export class DeriveError extends Error {
  constructor(readonly code: DeriveCode, detail: string) { super(`${code}: ${detail}`); }
}

export interface Derived { data: IgDriverData; sendChain: UiSelectorChain }

interface Shot { entry: RecordedCapture; tree: UiTree; nodes: UiNode[]; fallback: UiTree }

const sig = (n: UiNode): NodeSignature => ({ resourceId: n.resourceId, className: n.className });
const sameSig = (a: NodeSignature, b: NodeSignature): boolean => a.resourceId === b.resourceId && a.className === b.className;
const boundsText = (n: UiNode): string => (n.bounds === null ? '' : `[${n.bounds.x},${n.bounds.y}][${n.bounds.x + n.bounds.w},${n.bounds.y + n.bounds.h}]`);
const ancestorsOf = (nodes: readonly UiNode[], n: UiNode): UiNode[] =>
  nodes.filter((a) => n.path.startsWith(`${a.path}/`)).sort((a, b) => b.path.length - a.path.length);
const isInside = (n: UiNode, container: UiNode): boolean => n.path.startsWith(`${container.path}/`);

function load(rec: Recording): Shot[] {
  return rec.manifest.captures.map((entry) => {
    const tree = parseUiDump(rec.read(entry.appium));
    const fallback = parseUiDump(rec.read(entry.uiautomator));
    if (tree === null || fallback === null) throw new DeriveError('DERIVE_CHAIN', `${entry.name}: a dump does not parse`);
    return { entry, tree, nodes: flattenTree(tree), fallback };
  });
}

/** The node an anchor points at, checked against the attributes the recorder saw. */
function anchorNode(shot: Shot, name: string): UiNode | null {
  const ref = shot.entry.anchors.find((a) => a.name === name);
  if (ref === undefined) return null;
  const n = shot.nodes[ref.index];
  if (n === undefined || n.resourceId !== ref.resourceId || n.className !== ref.className || boundsText(n) !== ref.bounds) {
    throw new DeriveError('DERIVE_ANCHOR_MISMATCH', `${shot.entry.name}: node ${ref.index} is not the ${name} the operator picked`);
  }
  return n;
}

/** The chain for `node`: every selector that finds exactly it on its capture (resource id, then an approved content
 *  description, then — when allowed — an approved text), else its structural path; checked on the uiautomator dump of
 *  the same screen (the raw-adb backend) and never ambiguous on another capture of the same class. */
function chainFor(shot: Shot, node: UiNode, approved: ReadonlySet<string>, opts: { allowText: boolean }, sameClass: readonly Shot[]): UiSelectorChain {
  const unique = (s: UiSelector): boolean => { const r = resolveChain(shot.tree, [s]); return r.kind === 'found' && r.node === node; };
  const chain: UiSelector[] = [];
  if (node.resourceId !== '' && unique({ strategy: 'resource-id', value: node.resourceId })) chain.push({ strategy: 'resource-id', value: node.resourceId });
  if (node.contentDesc !== '' && approved.has(node.contentDesc) && unique({ strategy: 'content-desc', value: node.contentDesc })) chain.push({ strategy: 'content-desc', value: node.contentDesc });
  if (opts.allowText && node.text !== '' && approved.has(node.text) && unique({ strategy: 'text', value: node.text })) chain.push({ strategy: 'text', value: node.text });
  if (chain.length === 0) chain.push({ strategy: 'structural', value: node.path });
  const onFallback = resolveChain(shot.fallback, chain);
  if (onFallback.kind !== 'found' || onFallback.node.resourceId !== node.resourceId || boundsText(onFallback.node) !== boundsText(node)) {
    throw new DeriveError('DERIVE_CHAIN', `${shot.entry.name}: the chain of ${node.resourceId || node.path} does not find the same node in the uiautomator dump`);
  }
  for (const other of sameClass) {
    if (resolveChain(other.tree, chain).kind === 'AMBIGUOUS') throw new DeriveError('DERIVE_CHAIN', `${other.entry.name}: the chain of ${node.resourceId || node.path} is ambiguous`);
  }
  return chain;
}

/** The message bubbles holding the run's tokens (a token typed into a text field is a draft, not a bubble). */
const tokenNodes = (shot: Shot): Array<{ node: UiNode; direction: 'INBOUND' | 'OUTBOUND' }> =>
  shot.entry.tokens.flatMap((t) => {
    const n = shot.nodes.find((x) => x.text === t.token && !x.className.endsWith('EditText') && x !== shot.nodes[shot.entry.compose?.index ?? -1]);
    return n === undefined ? [] : [{ node: n, direction: t.direction }];
  });

/** The scrollable container holding every given node (their nearest common scrollable ancestor). */
function listOf(shot: Shot, inside: readonly UiNode[]): UiNode | null {
  const first = inside[0];
  if (first === undefined) return null;
  return ancestorsOf(shot.nodes, first).find((a) => a.scrollable && inside.every((n) => isInside(n, a))) ?? null;
}

const rowOf = (list: UiNode, n: UiNode): UiNode | null => list.children.find((c) => c === n || isInside(n, c)) ?? null;

function oneSignature(nodes: readonly UiNode[], what: string): NodeSignature {
  const first = nodes[0];
  if (first === undefined) throw new DeriveError('DERIVE_BUBBLE_INCONSISTENT', `no ${what} was recorded`);
  if (!nodes.every((n) => sameSig(sig(n), sig(first)))) throw new DeriveError('DERIVE_BUBBLE_INCONSISTENT', `${what} nodes differ between captures`);
  return sig(first);
}

function screenRules(shots: readonly Shot[], containerIds: readonly string[], pkg: string): ScreenRule[] {
  const ORDER = ['MESSAGE_REQUEST', 'PROFILE', 'SETTINGS_SENSITIVE', 'CHAT', 'CHAT_LIST'] as const;
  const idsOf = (s: Shot): Set<string> => new Set(frameNodes(s.tree, containerIds).filter((n) => n.packageName === pkg && n.resourceId !== '').map((n) => n.resourceId));
  const rules: ScreenRule[] = [];
  ORDER.forEach((cls, i) => {
    const own = shots.filter((s) => s.entry.screenClass === cls);
    if (own.length === 0) return;
    const later = shots.filter((s) => s.entry.screenClass === 'OTHER' || (ORDER as readonly string[]).indexOf(s.entry.screenClass) > i);
    const excluded = new Set(later.flatMap((s) => [...idsOf(s)]));
    const sets = own.map(idsOf);
    const common = [...(sets[0] ?? new Set<string>())].filter((id) => sets.every((s) => s.has(id)) && !excluded.has(id)).sort().slice(0, 5);
    if (common.length === 0) throw new DeriveError('DERIVE_NO_SCREEN_RULE', `${cls}: no resource id is on every ${cls} capture and on none of the others`);
    rules.push({ screenClass: cls, frameResourceIds: common, frameTexts: [] });
  });
  return rules;
}

/** An approved notification text → its anchored pattern (a placeholder matches any name). */
function patternOf(text: string, approved: ReadonlySet<string>, name: string): string {
  const parts = text.split(PLACEHOLDER_RE);
  const free = parts.filter((_, i) => i % 2 === 0).map((s) => s.trim()).filter((s) => s !== '');
  if (free.length === 0 || !free.every((s) => approved.has(s))) throw new DeriveError('DERIVE_PATTERN_NOT_APPROVED', `${name}: its text is not the app's approved wording`);
  return `^${parts.map((p, i) => (i % 2 === 1 ? '.+' : p.replace(/[.*+?^${}()|[\]\\]/g, '\\$&'))).join('')}$`;
}

function notificationData(rec: Recording): IgDriverData['ig']['notification'] {
  const m = rec.manifest;
  const approved = new Set(m.approvedLabels);
  const parsed = m.notifications.map((n) => {
    const records = parseNotificationDump(rec.read(n.file), 0) ?? [];
    const record = records.find((r) => n.token === null || r.text === n.token || r.messages.some((x) => x.text.includes(n.token ?? ''))) ?? records[0];
    return { entry: n, record };
  });
  const text = parsed.filter((p) => p.entry.case === 'TEXT' || p.entry.case === 'TEXT_SECOND' || p.entry.case === 'TEXT_LAST').map((p) => p.record)
    .filter((r): r is NonNullable<typeof r> => r !== undefined);
  const first = text[0];
  if (first === undefined) throw new DeriveError('DERIVE_NO_DM_RECORD', 'no direct-message notification was recorded');
  const dm = [...new Set(text.map((r) => r.channelId).filter((c): c is string => c !== null))];
  const request = parsed.find((p) => p.entry.case === 'REQUEST')?.record;
  const requestChannelIds = request?.channelId !== undefined && request.channelId !== null && !dm.includes(request.channelId) ? [request.channelId] : [];
  const fields = [['shortcut', (r: typeof first) => r.shortcutId], ['tag', (r: typeof first) => r.tag], ['key', (r: typeof first) => r.key]] as const;
  const stable = fields.find(([, get]) => get(first) !== null && text.every((r) => get(r) === get(first)));
  if (stable === undefined) throw new DeriveError('DERIVE_NO_STABLE_KEY', 'no record field stays the same across the messages of one conversation');
  const inbound = first.messages.find((x) => x.sender !== null && x.sender !== first.selfDisplayName);
  const identityField = normaliseUsername(first.title ?? '') === PEER.username ? 'title' as const
    : normaliseUsername(first.conversationTitle ?? '') === PEER.username ? 'conversationTitle' as const
      : normaliseUsername(inbound?.sender ?? '') === PEER.username ? 'sender' as const : null;
  const token = parsed.find((p) => p.entry.case === 'TEXT')?.entry.token ?? '';
  const textPrefixedWithTitle = first.title !== null && first.messages.some((x) => x.text === `${first.title}: ${token}`);
  const KINDS: Record<string, Pick<IgNotificationPattern, 'kind' | 'mediaKind'>> = {
    PHOTO: { kind: 'MEDIA', mediaKind: 'image' }, VOICE: { kind: 'MEDIA', mediaKind: 'voice-note' }, REACTION: { kind: 'REACTION', mediaKind: null }, CALL: { kind: 'CALL', mediaKind: null },
  };
  const patterns: IgNotificationPattern[] = parsed.filter((p) => KINDS[p.entry.case] !== undefined && p.record !== undefined).map((p) => {
    const r = p.record;
    const last = r?.messages[r.messages.length - 1]?.text ?? r?.text ?? '';
    const t = textPrefixedWithTitle && r?.title !== null && r?.title !== undefined && last.startsWith(`${r.title}: `) ? last.slice(r.title.length + 2) : last;
    return { ...(KINDS[p.entry.case] as Pick<IgNotificationPattern, 'kind' | 'mediaKind'>), regex: patternOf(t, approved, p.entry.name) };
  });
  return { dmChannelIds: dm, requestChannelIds, keyField: stable[0], identityField, textPrefixedWithTitle, patterns };
}

export function deriveIgData(rec: Recording): Derived {
  const m = rec.manifest;
  const approved = new Set(m.approvedLabels);
  const shots = load(rec);
  const of = (cls: string): Shot[] => shots.filter((s) => s.entry.screenClass === cls);
  const chats = of('CHAT');

  // The message list of the conversation screen: the scrollable container of the run's tokens.
  const threadLists = chats.filter((s) => tokenNodes(s).length > 0).map((s) => ({ s, list: listOf(s, tokenNodes(s).map((t) => t.node)) }));
  const firstList = threadLists[0];
  if (firstList === undefined || firstList.list === null) throw new DeriveError('DERIVE_LIST_INCONSISTENT', 'no conversation capture shows a token inside a scrollable list');
  if (firstList.list.resourceId === '') throw new DeriveError('DERIVE_LIST_WITHOUT_ID', `${firstList.s.entry.name}: the message list has no resource id (C11-5 needs one)`);
  const listId = firstList.list.resourceId;
  if (!threadLists.every((t) => t.list !== null && t.list.resourceId === listId)) throw new DeriveError('DERIVE_LIST_INCONSISTENT', 'the message list differs between conversation captures');

  // Bubbles, rows and the direction rule.
  const bubbles = threadLists.flatMap(({ s, list }) => tokenNodes(s).map((t) => ({ ...t, list: list as UiNode, row: rowOf(list as UiNode, t.node) })));
  const inbound = bubbles.filter((b) => b.direction === 'INBOUND');
  const outbound = bubbles.filter((b) => b.direction === 'OUTBOUND');
  const inText = oneSignature(inbound.map((b) => b.node), 'inbound bubble text');
  const outText = oneSignature(outbound.map((b) => b.node), 'outbound bubble text');
  let direction: IgDirectionRule;
  if (!sameSig(inText, outText)) direction = { kind: 'text-signature' };
  else {
    const inRows = inbound.map((b) => b.row).filter((r): r is UiNode => r !== null);
    const outRows = outbound.map((b) => b.row).filter((r): r is UiNode => r !== null);
    const rowSigs = (rows: UiNode[]): NodeSignature | null => (rows.length > 0 && rows.every((r) => sameSig(sig(r), sig(rows[0] as UiNode))) ? sig(rows[0] as UiNode) : null);
    const ri = rowSigs(inRows);
    const ro = rowSigs(outRows);
    if (ri !== null && ro !== null && !sameSig(ri, ro) && ri.resourceId !== '' && ro.resourceId !== '') direction = { kind: 'row-signature', inbound: ri, outbound: ro };
    else {
      const left = (b: (typeof bubbles)[number]): boolean => b.node.bounds !== null && b.list.bounds !== null && centreOf(b.node.bounds).x < centreOf(b.list.bounds).x;
      if (!inbound.every(left) || outbound.some(left)) throw new DeriveError('DERIVE_NO_DIRECTION_RULE', 'inbound and outbound bubbles differ neither by node nor by side');
      direction = { kind: 'geometry' };
    }
  }

  // Status labels the operator named must be seen inside the list.
  for (const label of Object.keys(m.statusLabels)) {
    const seen = threadLists.some(({ s, list }) => s.nodes.some((n) => isInside(n, list as UiNode) && (labelOf(n) === label || labelOf(n).startsWith(`${label} `))));
    if (!seen) throw new DeriveError('DERIVE_STATUS_UNSEEN', `the status label "${label}" is on no conversation capture`);
  }
  const confirms = Object.values(m.statusLabels).some((v) => v === 'sent' || v === 'delivered' || v === 'read');

  // The compose field: the focused field holding the typed token.
  const draft = chats.find((s) => s.entry.compose !== null && s.entry.tokens.some((t) => t.direction === 'OUTBOUND' && s.nodes[s.entry.compose?.index ?? -1]?.text === t.token));
  const composeNode = draft === undefined ? undefined : draft.nodes[draft.entry.compose?.index ?? -1];
  if (draft === undefined || composeNode === undefined) throw new DeriveError('DERIVE_NO_COMPOSE', 'no capture shows the typed token in a focused field');
  const composeField = chainFor(draft, composeNode, approved, { allowText: false }, chats);
  const empties = new Set<string>();
  for (const s of chats) {
    const r = resolveChain(s.tree, composeField);
    if (r.kind !== 'found' || r.node.text === '' || s.entry.tokens.some((t) => r.node.text.includes(t.token))) continue;
    if (!approved.has(r.node.text)) throw new DeriveError('DERIVE_COMPOSE_HINT_NOT_APPROVED', `${s.entry.name}: the empty compose field shows wording the operator did not approve`);
    empties.add(r.node.text);
  }

  // Header: the peer's name (title) and, when shown, username; never by text (the text is the customer's).
  const outside = (s: Shot, n: UiNode): boolean => !isInside(n, threadLists.find((t) => t.s === s)?.list ?? n);
  const titleShot = chats.find((s) => s.nodes.some((n) => outside(s, n) && labelOf(n) === PEER.name)) ?? chats.find((s) => s.nodes.some((n) => outside(s, n) && normaliseUsername(labelOf(n)) === PEER.username));
  const titleNode = titleShot?.nodes.find((n) => outside(titleShot, n) && labelOf(n) === PEER.name) ?? titleShot?.nodes.find((n) => outside(titleShot, n) && normaliseUsername(labelOf(n)) === PEER.username);
  if (titleShot === undefined || titleNode === undefined) throw new DeriveError('DERIVE_NO_HEADER_TITLE', "no conversation capture shows the peer's name in its header");
  const selectors: Record<string, UiSelectorChain> = {
    composeField, messageList: [{ strategy: 'resource-id', value: listId }], headerTitle: chainFor(titleShot, titleNode, approved, { allowText: false }, chats),
  };
  const userNode = titleShot.nodes.find((n) => n !== titleNode && outside(titleShot, n) && normaliseUsername(labelOf(n)) === PEER.username);
  if (userNode !== undefined) selectors['headerUsername'] = chainFor(titleShot, userNode, approved, { allowText: false }, chats);

  // Anchors the operator pointed at.
  const anchored = (cls: string, name: string, required: boolean, allowText = true): void => {
    for (const s of of(cls)) {
      const n = anchorNode(s, name);
      if (n !== null) { selectors[name] = chainFor(s, n, approved, { allowText }, of(cls)); return; }
    }
    if (required) throw new DeriveError('DERIVE_ANCHOR_MISSING', `${name} was not picked on any ${cls} capture`);
  };
  anchored('CHAT', 'threadHeader', true, false);
  if (m.role === 'BUSINESS') {
    anchored('OTHER', 'directEntry', true);
    anchored('CHAT_LIST', 'requestsEntry', false);
    anchored('MESSAGE_REQUEST', 'acceptButton', false);
  }
  const sendShot = chats.find((s) => s.entry.anchors.some((a) => a.name === 'send'));
  const sendNode = sendShot === undefined ? null : anchorNode(sendShot, 'send');
  if (sendShot === undefined || sendNode === null) throw new DeriveError('DERIVE_ANCHOR_MISSING', 'send was not picked');
  const sendChain = chainFor(sendShot, sendNode, approved, { allowText: true }, chats);
  const folders = of('CHAT_LIST').flatMap((s) => s.entry.anchors.filter((a) => a.name === 'folder').map((a) => {
    const n = s.nodes[a.index];
    if (n === undefined || n.resourceId !== a.resourceId) throw new DeriveError('DERIVE_ANCHOR_MISMATCH', `${s.entry.name}: folder node ${a.index}`);
    return chainFor(s, n, approved, { allowText: true }, of('CHAT_LIST'));
  }));

  // Profile username.
  const profileShot = of('PROFILE').find((s) => s.nodes.some((n) => normaliseUsername(labelOf(n)) === PEER.username));
  const profileNode = profileShot?.nodes.find((n) => normaliseUsername(labelOf(n)) === PEER.username);
  if (profileShot === undefined || profileNode === undefined) throw new DeriveError('DERIVE_NO_PROFILE_USERNAME', "no profile capture shows the peer's username");
  selectors['profileUsername'] = chainFor(profileShot, profileNode, approved, { allowText: false }, of('PROFILE'));

  // Inbox (business app): the row that previews a token, its title and preview nodes — from the main inbox capture
  // when it previews one (the requests folder may draw its rows differently); every list that previews a token (the
  // inbox, the requests folder) is a message-list container: its previews are customer text (C11-5).
  let inbox: IgDriverData['ig']['inbox'] = null;
  const previewLists: string[] = [];
  if (m.role === 'BUSINESS') {
    const tokens = m.captures.flatMap((c) => c.tokens.map((t) => t.token)).concat(m.notifications.flatMap((n) => (n.token === null ? [] : [n.token])));
    const listShots = [...of('CHAT_LIST')].sort((a, b) => Number(b.entry.name === 'inbox') - Number(a.entry.name === 'inbox'));
    const previews = listShots.flatMap((s) => s.nodes.filter((n) => tokens.some((t) => n.text.includes(t))).map((n) => ({ s, preview: n })));
    for (const p of previews) {
      const l = listOf(p.s, [p.preview]);
      if (l === null || l.resourceId === '') throw new DeriveError('DERIVE_LIST_WITHOUT_ID', `${p.s.entry.name}: the inbox list has no resource id (C11-5 needs one)`);
      if (!previewLists.includes(l.resourceId)) previewLists.push(l.resourceId);
    }
    const found = previews[0];
    if (found === undefined) throw new DeriveError('DERIVE_INBOX_WITHOUT_ROW', 'no inbox capture previews a token');
    const list = listOf(found.s, [found.preview]);
    if (list === null || list.resourceId === '') throw new DeriveError('DERIVE_LIST_WITHOUT_ID', `${found.s.entry.name}: the inbox list has no resource id (C11-5 needs one)`);
    const row = rowOf(list, found.preview);
    const title = row === null ? undefined : [row, ...flattenTree({ roots: [row] })].find((n) => labelOf(n) === PEER.name || normaliseUsername(labelOf(n)) === PEER.username);
    if (row === null || title === undefined) throw new DeriveError('DERIVE_INBOX_WITHOUT_ROW', `${found.s.entry.name}: the previewing row shows no peer name`);
    inbox = { list: sig(list), row: sig(row), title: sig(title), preview: sig(found.preview), time: null };
  }

  const containerIds = [listId, ...previewLists.filter((id) => id !== listId)];
  const dialogs: DialogRule[] = [];
  const data: IgDriverData = {
    packageName: m.packageName, versionName: m.versionName, selectors, screens: screenRules(shots, containerIds, m.packageName), dialogs,
    restrictionTexts: IG_RESTRICTION_TEXTS, loggedOutNotificationTexts: [], notOnWhatsAppTexts: [],
    messageListContainerIds: containerIds, chatPaneResourceId: listId,
    ig: {
      role: m.role, bubbleText: { inbound: inText, outbound: outText }, direction,
      statusLabels: m.statusLabels as Record<string, BubbleDelivery>, composeEmptyTexts: [...empties].sort(),
      sentWhenNoPendingIndicator: m.role === 'PROBE' && !confirms, inbox, folders, notification: notificationData(rec),
    },
  };
  const problems = igDriverDataProblems(data);
  if (problems.length > 0) throw new DeriveError('DERIVE_PROBLEMS', problems.join('; '));
  return { data, sendChain };
}
```

`v2/services/phone/test/recorded/render-data.ts`:

```ts
// v2/services/phone/test/recorded/render-data.ts — the source text of the two generated modules of a recorded package:
// src/domain/apps/<package>/recorded-data.ts (the driver data) and src/domain/apps/<package>/selectors.ts (the Send
// chain, referenced only by send-tap.ts — spec §13.2 rule 8, plan 01c X10).
import type { UiSelectorChain } from '@jeeta/contracts';
import type { IgDriverData } from '../../src/domain/apps/instagram-family/ig-data';

/** The business app and the probe app of the Instagram channel (D-IG-PROBE-APP = lite; Task 26 changes it). */
export const RECORDED_PACKAGES = ['com.instagram.android', 'com.instagram.lite'] as const;

export interface GeneratedNames { dataConst: string; packageConst: string; sendConst: string }

/** The exported names per recorded package. */
export const GENERATED: Readonly<Record<'com.instagram.android' | 'com.instagram.lite', GeneratedNames>> = {
  'com.instagram.android': { dataConst: 'INSTAGRAM_DATA', packageConst: 'INSTAGRAM_PACKAGE', sendConst: 'SEND_BUTTON_INSTAGRAM' },
  'com.instagram.lite': { dataConst: 'INSTAGRAM_LITE_DATA', packageConst: 'INSTAGRAM_LITE_PACKAGE', sendConst: 'SEND_BUTTON_INSTAGRAM_LITE' },
};

const banner = (pkg: string, version: string, file: string, what: string): string =>
  `// v2/services/phone/src/domain/apps/${pkg}/${file} — GENERATED by test/recorded/generate-driver-data.spec.ts from\n` +
  `// test/fixtures/${pkg}/${version}/ (plan 12 Task 21). Do not edit: record the app again and regenerate\n` +
  `// (UPDATE_DRIVER_DATA=1). ${what}\n`;

export function renderDataModule(data: IgDriverData, names: GeneratedNames): string {
  return `${banner(data.packageName, data.versionName, 'recorded-data.ts', 'Driver data of the validated version (spec §7.5 "Sürücüler").')}` +
    `import type { IgDriverData } from '../instagram-family/ig-data';\n\n` +
    `export const ${names.dataConst}: IgDriverData = ${JSON.stringify(data, null, 2)};\n`;
}

export function renderSelectorsModule(packageName: string, versionName: string, send: UiSelectorChain, names: GeneratedNames): string {
  return `${banner(packageName, versionName, 'selectors.ts', 'The Send button: imported ONLY by src/adapters/outbound/apps/send-tap.ts.')}` +
    `import type { UiSelectorChain } from '@jeeta/contracts';\n\n` +
    `export const ${names.packageConst} = '${packageName}';\n` +
    `export const ${names.sendConst}: UiSelectorChain = ${JSON.stringify(send, null, 2)};\n`;
}
```

`docs/v2/contracts.md` already holds C12-5 and C12-10 (D329, D331): verify they are present —
`grep -n 'The Instagram driver data\*\* (phone-internal' docs/v2/contracts.md` prints §6.5(e)'s paragraph and
`grep -n "IG_RESTRICTION_TEXTS = \['Try Again Later'" docs/v2/contracts.md` prints the "Restriction and login" bullet of
§6.5(e) — and run `pnpm contracts:check` from `v2/` (exit 0). Nothing is inserted.

- [ ] **Step 4: Run it and see it pass**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs test/recorded/derive.spec.ts && pnpm --filter @jeeta/phone exec tsc -p tsconfig.json --noEmit`
Expected: `Tests: 10 passed, 10 total`; exit 0.

- [ ] **Step 5: Commit**

```bash
git add v2/services/phone/test/recorded \
  && git commit -m "test(v2-phone): derive Instagram driver data and Send chains from a recording"
```
