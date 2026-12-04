# WhatsApp Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A customer's WhatsApp Business message is read from the phone's notifications, answered through WhatsApp Business by a fenced `wa.me` flow whose recipient is proven by number and whose delivery is proven by the bubble's tick, saved contacts are upgraded from weak to strong identity from the contact-info screen, and the monitor's WhatsApp probe (the WhatsApp app on the same phone) proves the loop every 30 minutes — with every selector derived from sanitised recordings of the owner's phone, the canary and the fallback drill passed on the real apps.

**Architecture:** WhatsApp is a driver on plan 11's framework and plan 12's recording toolkit, not a new pipeline: pure WhatsApp rules live in `domain/apps/whatsapp/` (the spec type, label parsing, screen and notification parsers); the owner records both WhatsApp apps with plan 12's recorder, to which this plan adds WhatsApp's catalogue and its number rule (`node dist/run.js rec-wa …` in `v2/experiments/phone/src/rec/`, D323); a test-code derivation (`test/recorded/whatsapp/`) run by plan 12's generator writes each package's `driver-spec.generated.ts` and `selectors.ts`; one `AppFlow` factory (`application/flows/whatsapp/whatsapp.flow.ts`) serves both WhatsApp Business and the WhatsApp probe app inside plan 11's ten-step `FlowRunner`. The monitor's phone probe port, adapter and `PhoneProbeScenario` are plan 12's (D327); this plan registers `WHATSAPP` in `PHONE_PROBE_KINDS`.

**Tech Stack:** Node 24.21.0, pnpm 12.8.1, TypeScript 6.0.3 (strict, `module node20`), zod 4.6.5, Jest 30.5.2 + `@swc/jest` 0.2.39, NestJS 11.2.7 (edge only, unchanged), Prisma 7.10.0 (no schema change), NATS 2.15 through `@jeeta/bus-nats`; webdriverio 9.32.0, Appium 3.8.0 + `appium-uiautomator2-driver` 8.7.0, Android platform-tools 37.0.1, ADBKeyboard v2.4-dev (all as pinned by plans 05 and 11); console: React 18.3.1, Vitest 2.1.9, @testing-library/react 16.3.2. No new dependency.

**Spec:** `docs/superpowers/specs/2026-10-02-jeeta-v2-architecture-design.md` (sections §3 B2 and B4; §7.3 channel text length; §7.5 "Gelen mesaj", "Gözlem defteri", "Uzlaştırma", "Karşı tarafın kimliği", "Gönderim", "Sürücüler, diyaloglar ve sürüm kapısı", "Prob hesapları", "Cihazda doğrulanacaklar" experiments 7 and 8; §8.4; §9.1 K3 rows and the WhatsApp cadence; §9.6; §10.3; §10.6; §13.1; §13.2 rules 8 and 13; §14 plan 13 row, M4 and "Sıralama notları") and
`docs/v2/contracts.md` (§3.8 `findPersonalData` "Sanitised device dumps"; §4.1 channel registry and its **Conditional** C13-14; §4.3; §4.6 probe token; §6.5 all — (b) "The recorded fixtures of an app version", (e) the flow targets, "The WhatsApp driver family", "Inbound", "Sweep", "Muted", "Restriction and login", the **Conditional** C13-15, (i) "Recording sessions and the device lane"; §6.6(e) `PhoneProbeClient`, `ProbeMarkerSigner`, `ProbeScenario`, §6.6(f) `run-probe`, §6.6(h) "Phone scenario" and "Failure classes"; §7.3 the board's canary buttons; D56, D88, D183, D197, D211, D236, D249, D323–D331, D335–D337; plan 11's C11-3, C11-5, C11-9, C11-16; plan 01c's X10)

**Depends on:** `2026-10-02-jeeta-v2-01a-foundation-workspace-libs.md`, `2026-10-02-jeeta-v2-01b-foundation-bus-persistence-infra.md` (all three part files), `2026-10-02-jeeta-v2-01c-foundation-arch-testkit-ci.md` (Task 9's scanner is edited by this plan's Task 1), `2026-10-02-jeeta-v2-03-monitor-service.md` (all three part files), `2026-10-02-jeeta-v2-04-gateway-console.md` (the board's `ProbesPanel`), `2026-10-02-jeeta-v2-05-phone-liveness-device-experiments.md` (both part files, with the owner's experiment results recorded in `docs/v2/device-experiments.md`), `2026-10-02-jeeta-v2-07-conversation-service.md`, `2026-10-02-jeeta-v2-08-agent-service.md`, `2026-10-02-jeeta-v2-09-email-end-to-end.md` (the monitor's `ProbeMarkerSigner`, `ContractProbeMarkerSigner`, `RUN_DEADLINE_RESERVE_MS`, `RecordingRunIo`, `FakeProbeMarkerSigner`), `2026-10-02-jeeta-v2-10-operations-baseline.md` (both part files: `update.sh`), `2026-10-02-jeeta-v2-11-phone-messaging-core.md` (all four part files, merged), and `2026-10-02-jeeta-v2-12-instagram-dm.md` (all three part files, merged — M3 before M4, spec §14): its Task 1 (`v2/tools/experiments-gate/decisions.mjs`), Task 7 (the flow targets and the titled-row sweep with `TITLE_MISMATCH`), Task 10 (the login check, `LOGIN_MISSES_FOR_LOGGED_OUT`), Tasks 11–13 (the recorder `v2/experiments/phone/src/rec/`, its deny-by-default sanitiser, `test/recorded/manifest.ts` and `render-data.ts`), Tasks 15–17 (the monitor's phone probe port, `BusPhoneProbeClient`, `FakePhoneProbeClient`, `PhoneProbeScenario`, `PHONE_PROBE_KINDS`), Task 21 (the generator `generate-driver-data.spec.ts`), Task 23 (the device lane) and the rule-13 scanner's masked-word clause (D337).

**Parts:** this plan is split in two files with this same header (PLAN-RULES 18): `2026-10-02-jeeta-v2-13-whatsapp.md` holds Tasks 1–12 (everything that is built and proven without the owner's phone); `2026-10-02-jeeta-v2-13-whatsapp-part-2.md` holds Tasks 13–23 (the recording session on the owner's phone, the derived drivers, the production wiring, the experiment-gated contingencies 16–19, the real-app fallback drill, the canary, the owner's checks and the verification task). Execute the tasks in number order across both files.

## Global Constraints

- WhatsApp sends only to an E.164 number. The reply's chat is opened in the same flow by `am start -W -a android.intent.action.VIEW -d https://wa.me/<E.164 digits>?text=<encodeURIComponent(body)> -p com.whatsapp.w4b` (the probe's send: `-p com.whatsapp`); the body arrives in the compose field and flow step 4 compares it byte for byte before the fence, else `FAILED{false, TEXT_MISMATCH}` (spec §7.5 "Gönderim" step 4; D193).
- Recipient proof (spec §7.5 "Karşı tarafın kimliği"): the chat was opened by `wa.me/<E.164>` in this flow and WhatsApp's "not on WhatsApp" message did not appear (`RECIPIENT_UNKNOWN`, detail `NOT_ON_WHATSAPP`); on the first send to a person the contact-info screen's number must equal the E.164 and the header title is recorded; a later send whose title differs from the recorded one reads the contact info again. A display name is never proof.
- Delivery (spec §7.5 step 9): a new outbound bubble below the anchor with at least one tick (`sent`, `delivered` or `read`) is `SENT`; a clock-icon bubble stays `VERIFYING` 60 s, then `UNCONFIRMED{QUEUED_ON_DEVICE}`. After `TAP_INTENDED` every interruption is `UNCONFIRMED` and the intent is never re-run (D243).
- Weak → strong (spec §7.5): a saved contact's notification carries no number; the thread is `WEAK_IDENTITY` and only human-answerable until a reconciliation reads the number from the contact-info screen, which upgrades the thread and sends `v2.conversation.cmd.merge-contact`. A weak thread is opened through its chat-list title only when that chat shows the thread's newest inbound texts (C13-5, C13-6; D328).
- Screen classification and restriction detection read only app-frame nodes, never a node inside `messageListContainerIds` (the message list, the chat list, the chat header, the contact-info card); every rule is proven on recordings where the same text sits inside a bubble (spec §7.5; C11-5).
- Never invent a selector (spec §14 "Sıralama notları"; D323): every resource id, content description, literal and structural path of a production spec — the Send chain included — comes from a recorded, sanitised dump through `deriveWaSpec` (test code, `v2/services/phone/test/recorded/whatsapp/`); the generated modules `src/domain/apps/<package>/driver-spec.generated.ts` and `src/domain/apps/<package>/selectors.ts` are written only by plan 12's generator (`UPDATE_DRIVER_DATA=1 … generate-driver-data.spec.ts`), never by hand. The documented restriction texts (`WA_DOCUMENTED_RESTRICTION_TEXTS`, D331) and the AOSP USB-debugging prompt are the two exceptions, each marked UNVERIFIED until recorded.
- Only `v2/services/phone/src/adapters/outbound/apps/send-tap.ts` taps Send; `SEND_BUTTON_*` constants live only in `src/domain/apps/<package>/selectors.ts` (spec §13.2 rule 8; plan 01c X10).
- Public repository (spec §10.6, §13.2 rule 13; contracts §6.5(i), D323): a raw capture never leaves `/var/lib/jeeta-phone/experiments/rec-wa-<runId>/raw/` (0700/0600); only `…/rec-wa-<runId>/fixtures/<package>/<versionName>/` may be copied into `v2/services/phone/test/fixtures/<package>/<versionName>/`, after the owner read it and `pnpm scan:test-data` passed; numbers become `+90 500 000 00 01` (the recording's own account), `… 02` (its counterpart), `… 99` (the unassigned number), others `… 10`, `… 11`, … of the reserved block (D249); every message the session sends is one of the run's tokens `JRC-<run id>-<nn>`; every committed file passes `findPersonalData` with no finding. Test numbers are only `+90 500 000 00 00`–`99` and `+44 7700 900000`–`900999`; realistic-looking values in tests are assembled at run time.
- Risk gate (spec §10.3): `node dist/run.js rec-wa …` refuses while `v2-control.metaRiskAccepted` is not set (`requireRiskAccepted`, read while the phone service still runs); it also refuses while `jeeta-phone.service` is active (one UiAutomation client; spec §7.5), and the device lane runs only with the service stopped.
- Version gate and canary (spec §7.5 "Sürüm kapısı"; D197, D324): an unvalidated `com.whatsapp.w4b` version sends only to the paired probe; its `BUSINESS` version row is validated after 100 probe turns for its first version (20 for every later one), ≥ 3 min apart (`CANARY_SPACING_MS` = 180,000 ms), ≥ 99 % success and zero wrong sends, with `fixturesRef` = `v2/services/phone/test/fixtures/com.whatsapp.w4b/<versionName>/`; the probe app `com.whatsapp` (its `PROBE` row) revalidates itself after 20 turns.
- WhatsApp probe (spec §9.1; contracts §6.6(h), D327): transport every 30 min, full twice a day; one turn; text `PROBE_TRANSPORT_TEXT` / `PROBE_FULL_QUESTION_TEXT` + `' '` + `imToken(runId, depth, probeIdentity, businessIdentity)`; `PhoneProbeClient.observe` every 5 s until `PROBE_TURN_TIMEOUT_MS.PHONE` (900,000 ms) or `RUN_DEADLINE_RESERVE_MS` (30,000 ms) before the run's deadline; pass on `probeAckText(runId)` (transport) or `PROBE_FULL_EXPECTED_TOKEN` case-insensitive (full); a probe that never got the lease is `DEFERRED`.
- Logout (spec B2 "Uygulama oturumu kapandı": WhatsApp ≤ 65 dk, yalnız probla): a logged-out WhatsApp Business is detected by the probe only, within 65 minutes — two failed 30-minute transport runs turn K3 down (P1). No logged-out screen or notice of WhatsApp is ever recorded (recording one means logging the business account out, which risks it), so `loggedOutNotificationTexts` is empty and no `LOGIN` screen rule exists; plan 12's login check (D325) also runs for WhatsApp and may report `loggedIn: false` sooner after two inconclusive checks, but the bound does not rest on it. No claim of ≤ 35 minutes is made for WhatsApp.
- Channel registry `WHATSAPP.maxTextLength` = 4,096 (contracts §4.1) unless experiment 5's `D-MAX-TEXT-WA` or Task 20's `D13-WA-LINK-MAX-CHARS` (the longest body `wa.me` carries exactly, C13-16) is lower (Task 19); spec §7.3 "WhatsApp 4.096 … cihaz deneyleri doğrularsa".
- Device-lane and recording runs on the owner's phone stop `jeeta-phone.service`; that raises `monitor.service-down:phone` (P1) for the duration — the owner acknowledges it on Telegram.
- Branch `feat/v2-13-whatsapp`; commits `feat(v2-phone): …`, `feat(v2-monitor): …`, `feat(v2-console): …`, `feat(v2-test-kit): …`, `test(v2-phone): …`, `docs(v2-phone): …` — plain conventional commits with no AI/Claude trailer, footer or marker, author and committer the owner.

## Review Focus

1. **A reply goes to the wrong person or twice (spec B4, R3).** Two contacts saved under the same name, a contact-info number that differs, an altered pre-filled draft, a number without WhatsApp whose message shows late, Appium dying around `TAP_INTENDED` — pinned by Task 9 `whatsapp.flow.spec.ts` ("a contact info showing another number is RECIPIENT_MISMATCH with zero taps (never a wrong person, R3)", "a draft the app altered is TEXT_MISMATCH before the fence, with zero taps and the field cleared", "waits for WhatsApp's online lookup: a \"not on WhatsApp\" message that shows late is still RECIPIENT_UNKNOWN"), Task 10 `whatsapp-reconcile.spec.ts` ("a row with the title of a thread whose number differs is never ingested into it (TITLE_MISMATCH)", "a chat with the same title but other messages is not this thread: nothing is upgraded") and Task 20 `whatsapp-fallback-drill.device.spec.ts` on the real apps.
2. **A customer's text halts the channel.** "Your account is restricted" written into a bubble, a chat-list preview, a contact name or an about line — pinned by Task 6 `wa-screens.spec.ts` ("a restriction text in a bubble, a list preview, a contact name or an about line halts nothing") and, on the real recordings, Task 14 `whatsapp-fixtures.spec.ts` ("a customer writing the restriction text into a bubble, a chat-list preview or a contact name never halts the channel").
3. **A real number, name or message is committed (spec §10.6, rule 13).** A JID or a group id carrying a number, a number shown to the operator for approval, a name left unmasked — pinned by Task 1 `personal-data.messaging-ids.spec.ts`, Task 2 `sanitise-fixture.numbers.spec.ts` ("keeps reserved numbers and tokens, masks every other text, and offers the operator no number to approve", "a messaging id keeps its shape …", "keeps the messaging ids in shape with the number reserved …"), Task 4 `record-whatsapp.spec.ts` ("records every required step and writes only sanitised fixtures …", "… refuses a fixture that still holds a real number") and Task 14 `whatsapp-fixtures.spec.ts` ("holds sanitised data only").
4. **A customer message is missed or lands in the wrong thread.** A saved contact whose notification has no number, a muted business chat, a group message, a dismissed notification — pinned by Task 7 `wa-notifications.spec.ts` ("an id without a number keeps the thread weak …", "groups are never 1:1 …"), Task 10 `whatsapp-reconcile.spec.ts` ("a named row stands for the one thread with its title …", "a muted business chat marks its thread and the account muted") and Task 14 ("keys the recorded notifications …").
5. **A probe failure is classed on the wrong side** (the owner paged for the probe app's own fault, or a dead loop never counted). Plan 12's `phone-probe.scenario.spec.ts` pins every row of contracts §6.6(h) "Failure classes" for the shared class; Task 12 adds the `WHATSAPP` cases in their own file, `phone-probe.whatsapp.spec.ts` ("a WhatsApp probe that never got the lease is DEFERRED; one that was never seen by WhatsApp Business is SYSTEM_SIDE INBOUND_NOT_SEEN, classified before the run deadline", "the WhatsApp probe app logged out (probeSideHealthy false) is PROBE_SIDE, never the business's outage").

---

## Contract additions

Every addition this plan proposed (C13-1 … C13-15) is merged into `docs/v2/contracts.md` (the third merge, D323–D337);
several were merged **with change**, and the merged text is what this plan implements. Task 1 inserts nothing: it
verifies (`pnpm contracts:check`). Where each one is now:

| Proposed | Merged as | What changed |
|---|---|---|
| C13-1 recording sessions | §6.5(i) "Recording sessions and the device lane", D323 | one toolkit, plan 12's: `node dist/run.js rec-wa business\|probe [--package <pkg>]` in the experiments package (`catalogue-wa.ts`, `record-whatsapp.ts`), run as `jeeta-phone` after `requireRiskAccepted` with `jeeta-phone.service` stopped; raw captures under `/var/lib/jeeta-phone/experiments/rec-wa-<runId>/raw`; tokens `JRC-<8 hex>-<nn>`; plan 12's deny-by-default sanitiser with WhatsApp's `numbers` rule (`phones.ts`); no `jeeta-phone record`, no `RecordingStore`, no `/var/lib/jeeta-phone/recordings` |
| C13-2 driver data | §6.5(e) "The WhatsApp driver family", §6.5(b) "The recorded fixtures of an app version", the code-location row "Phone app drivers", D323 | the derivation (`derive-wa-spec.ts`, `derive-chain.ts`, `WaManifest`) is test code under `v2/services/phone/test/recorded/whatsapp/`; `driver-spec.generated.ts` and `selectors.ts` are written only by plan 12's generator; notification fixtures are `notif-<case>.txt`; `manifest.json` is plan 12's header plus the `WaManifest` part; no `jeeta-phone derive-driver` |
| C13-3 thread key | §6.5(e) "Inbound", D329 | as proposed |
| C13-4 muted | `ChatListRow.muted`, §6.5 "Muted", D330 | as proposed; `phone.version-check` ORs its importance read with the threads and never clears a thread's mute |
| C13-5, C13-6 sweep, `ReadTarget` | §6.5(e) flow targets and "Sweep", D328 | merged with plan 12's C12-1: one `ReadTarget` (`lastInboundText?` from plan 12, `expectTexts?` from this plan); plan 12's `threadOfTitledRow` and `TITLE_MISMATCH` branch; this plan adds the weak-thread proof |
| C13-7 login check | replaced by plan 12's C12-2, §6.5(e) "Restriction and login", D325 | an inconclusive end screen is re-checked at the next tick; `LOGIN_MISSES_FOR_LOGGED_OUT` = 2 records `loggedIn: false` without a halt; this plan does not edit the login check |
| C13-8 composition | §6.5(e) "Composition (plan 13 C13-8)" | as proposed |
| C13-9, C13-10 probe port and scenario | §6.6(e), §6.6(h) "Phone scenario", D327 | owner plan 12 (Tasks 15–17); this plan appends `'WHATSAPP'` to `PHONE_PROBE_KINDS`, adds its registration case to plan 12's `phone-probes.spec.ts` and its scenario cases in its own `phone-probe.whatsapp.spec.ts`; the "whichever lands second" clauses are void |
| C13-11 `D13-` lines, device lane | §6.5(i), D337 | the device lane is plan 12 Task 23's; the gate reads through plan 12's `decisions.mjs` |
| C13-12 board canary buttons | §7.3 "Pano", D336 | built by this plan alone (Task 21), next to plan 12's per-account button on the Telefon screen |
| C13-13 scanner | §3.8 "Sanitised device dumps", D337 | the messaging-id clause is this plan's (Task 1); the masked-word clause is plan 12's |
| C13-14, C13-15 | §4.1 and §6.5(e), marked **Conditional** (D335) | the contingency task (19; 17 and 18) applies the shape and removes its sentence from the Conditional list when its condition holds |

One addition is new and not yet in the document (the merge agent inserts it; no task of this plan edits contracts.md
for it):

**C13-16 — §6.5(i), after the two `D13-` decision lines, and the C13-14 Conditional of §4.1:** the real-app drill
(Task 20) sends one reply of exactly `CHANNEL_IMPLEMENTATIONS['WHATSAPP/phone'].capabilities.maxTextLength` code points
(Turkish letters, an emoji, a line feed) through `wa.me`; when the compose field does not hold it byte for byte, Task 20
appends `- \`D13-WA-LINK-MAX-CHARS\`: \`<n>\`` (the code points the field held) to the section "Plan 13 — WhatsApp
recordings" of `docs/v2/device-experiments.md`, the gate prints it with `--recordings`, and C13-14 then applies with
the smaller of `D-MAX-TEXT-WA` and `D13-WA-LINK-MAX-CHARS` (spec §7.3 "WhatsApp 4.096 … cihaz deneyleri doğrularsa").

---

## File map

| File | Responsibility |
|---|---|
| `docs/v2/contracts.md` | verified only (Task 1); the **Conditional** C13-14 / C13-15 applied only in Tasks 17–19 |
| `v2/tools/experiments-gate/check-whatsapp-experiments.mjs`, `v2/services/phone/test/setup/plan13-setup.spec.ts` | the WhatsApp experiment gate on plan 12's `decisions.mjs` (C13-11, D337) |
| `v2/libs/test-kit/src/arch/personal-data.ts` (modify), `personal-data.messaging-ids.spec.ts` | C13-13's messaging-id clause in the rule-13 scanner |
| `v2/experiments/phone/src/rec/phones.ts`, `sanitise-fixture.ts` (modify, plan 12), `sanitise-fixture.numbers.spec.ts` | WhatsApp's number rule in plan 12's sanitiser (D323) |
| `v2/experiments/phone/src/rec/{catalogue-wa,manifest-wa,record-whatsapp}.ts`, `record-whatsapp.spec.ts` | the WhatsApp recording session on plan 12's toolkit |
| `v2/experiments/phone/src/rec/record.ts`, `v2/experiments/phone/src/run.ts` (modify, plan 12), `record.wa.spec.ts` | `node dist/run.js rec-wa business\|probe [--package <pkg>]` |
| `v2/services/phone/src/domain/apps/whatsapp/{wa-spec,wa-labels,wa-screens,wa-notifications}.ts` (+ specs) | the WhatsApp driver family: data shape, labels, parsers, notification rules (C13-2, C13-3) |
| `v2/services/phone/test/recorded/manifest.ts` (modify, plan 12), `test/recorded/whatsapp/{wa-manifest,derive-chain,derive-wa-spec,render-wa}.ts`, `derive-wa-spec.spec.ts` | the WhatsApp manifest and the derivation as test code (D323) |
| `v2/services/phone/src/application/flows/whatsapp/whatsapp.flow.ts` (+ spec) | the WhatsApp `AppFlow` for both packages |
| `v2/services/phone/test/support/{wa-synthetic,wa-syn-fixtures,wa-sim,wa-flow-rig}.ts` | synthetic spec and screens, a synthetic recording, the WhatsApp-shaped simulated phone, the flow rig |
| `v2/services/phone/src/domain/apps/thread-queue.ts` (Task 6), `src/application/flows/app-flow.ts` (Task 9), `src/application/observations/reconcile-thread.ts`, `src/application/flows/restart-recovery.ts`, `src/application/apps/app-watch.ts` (Task 10; all modify), `src/application/observations/newest-inbound-texts.ts`, `src/application/observations/whatsapp-reconcile.spec.ts` | the framework deltas C13-4 … C13-6 on plans 11 and 12 (D328, D330) |
| `v2/services/monitor/src/composition/phone-probes.ts`, `phone-probes.spec.ts` (both plan 12; modify), `src/application/probes/phone-probe.whatsapp.spec.ts` (new) | `WHATSAPP` in `PHONE_PROBE_KINDS` and its cases (D327) |
| `v2/console/src/board/panels.tsx` (modify), `v2/console/src/board/canary.test.tsx` | the board's canary buttons (C13-12, D336) |
| `v2/services/phone/test/fixtures/com.whatsapp.w4b/<versionName>/**`, `test/fixtures/com.whatsapp/<versionName>/**` | the sanitised recordings and their manifests (Task 13 recorded, Task 14 pointed) |
| `v2/services/phone/test/recorded/generate-driver-data.spec.ts` (modify, plan 12), `src/domain/apps/{com.whatsapp.w4b,com.whatsapp}/{driver-spec.generated,selectors}.ts` (generated) | the derived specs and Send chains (Task 14) |
| `v2/services/phone/test/drivers/whatsapp-fixtures.spec.ts` | the drivers against the recordings (Task 14) |
| `v2/services/phone/src/composition/{flows,messaging,wiring}.ts`, `src/adapters/outbound/apps/{send-tap,send-tap.spec}.ts` (modify), `src/composition/flows.whatsapp.spec.ts` | production wiring (C13-8, Task 15) |
| `v2/services/phone/test/device/whatsapp-fallback-drill.device.spec.ts` | experiment 8 and the maximum-length body on the real apps (Task 20), in plan 12's device lane |
| Only under Tasks 16–19: `src/composition/flows.ts`, `src/application/flows/whatsapp/whatsapp.flow.ts`, `test/support/wa-sim.ts`, `test/recorded/whatsapp/{wa-manifest,derive-wa-spec}.ts`, `test/recorded/generate-driver-data.spec.ts`, `src/adapters/outbound/apps/send-tap.ts`, `send-tap.confirm.spec.ts`, `test/setup/wa-max-text.spec.ts`, `docs/v2/contracts.md` | the experiment-gated contingencies |
| `docs/v2/device-experiments.md` (modify) | the `D13-` lines (Tasks 13, 20), experiments 7 and 8 on WhatsApp (Tasks 20, 21) |
| `v2/docs/runbooks/whatsapp.md` | the owner's runbook: recording, accounts, canary, drill, daily checks (Task 22) |

---

### Task 1: Branch, the WhatsApp experiment gate, the merged contracts and the scanner's messaging ids

**Files:**
- Verify (no edit): `docs/v2/contracts.md` (C13-1 … C13-15 merged, D323–D337)
- Create: `v2/tools/experiments-gate/check-whatsapp-experiments.mjs`
- Modify: `v2/libs/test-kit/src/arch/personal-data.ts` (plan 01c Task 9, with plan 12's masked-word clause)
- Test: `v2/libs/test-kit/src/arch/personal-data.messaging-ids.spec.ts`, `v2/services/phone/test/setup/plan13-setup.spec.ts`

**Interfaces:**
- Consumes: `decisionOf(doc: string, key: string): string` (`'—'` while unrecorded; the newest recorded line of a key wins, a real value over an earlier `not-run`) and `readExperimentsDoc(): string` (honours `DEVICE_EXPERIMENTS_MD`) from plan 12 Task 1, `v2/tools/experiments-gate/decisions.mjs` (D337); `docs/v2/device-experiments.md` (plan 05 Task 26: decision lines `- \`<key>\`: \`<value>\``); `findPersonalData(text: string, opts?: { file?: string }): PersonalDataFinding[]` with `RESERVED_PHONE_RES`, `RESERVED_DOMAIN_RE`, `EMAIL_RE`, `personalSpans` (plan 01c Task 9, `v2/libs/test-kit/src/arch/personal-data.ts`; its masked-word clause is plan 12's, D337); `pnpm contracts:check` (plan 01a A8); the device lane `pnpm --filter @jeeta/phone test:device` (plan 12 Task 23: `v2/services/phone/jest.device.config.cjs` runs `test/device/**/*.device.spec.ts`, the unit lane ignores `*.device.spec.ts`; D337).
- Produces: branch `feat/v2-13-whatsapp`; the gate `node tools/experiments-gate/check-whatsapp-experiments.mjs [--recordings]` (one `BRANCH <key> <value>` line per key, `BRANCH D13-WA-LINK-MAX-CHARS <n>` with `--recordings` when Task 20 recorded it, exit 1 while any key is `—` or `not-run`); the scanner's messaging-id clause (C13-13).

The device lane is plan 12's (D337): this plan adds only its spec `test/device/whatsapp-fallback-drill.device.spec.ts`
(Task 20) and the variables `PHONE_TEST_BUSINESS` and `PHONE_TEST_PROBE` it reads (contracts §6.5(i)). The masked-word
clause of the rule-13 scanner is plan 12's as well; this task adds only the messaging-id clause the WhatsApp sanitiser
needs (a reserved number before `@`).

- [ ] **Step 0: Branch, the merged contracts and the experiment gate (PLAN-RULES 17)**

Run from the repository root (plans 01a–12 are merged into `main`; plan 05's experiments 2–5 are recorded):

```bash
git switch main && git pull --ff-only && git switch -c feat/v2-13-whatsapp
```

Expected: `Switched to a new branch 'feat/v2-13-whatsapp'`.

`docs/v2/contracts.md` already holds every addition of this plan, merged (the "Contract additions" table above):
verify it — from the repository root

```bash
grep -c 'D323\|D327\|D328\|D337' docs/v2/contracts.md
grep -n 'rec-wa business|probe' docs/v2/contracts.md
grep -n 'plan 13 C13-14 (its Task 19' docs/v2/contracts.md
```

Expected: a count above `10`; one line in §6.5(i) "Recording sessions and the device lane"; one line in the
**Conditional** list of §4.1. Then from `v2/`: `pnpm contracts:check` — exit 0. Nothing is inserted (C13-16 is the
merge agent's).

Create `v2/tools/experiments-gate/check-whatsapp-experiments.mjs`:

```js
#!/usr/bin/env node
// v2/tools/experiments-gate/check-whatsapp-experiments.mjs — plan 13's gate on docs/v2/device-experiments.md (contracts
// §6.5(i), D337). Prints the recorded value of every key plan 13 reads, one `BRANCH <key> <value>` line each, through
// plan 12's shared reader (the newest recorded line of a key wins, a real value over an earlier `not-run`), and exits 1
// while any is `—`. With `--recordings` it also requires the two `D13-` lines the recording session (Task 13) writes,
// and prints `D13-WA-LINK-MAX-CHARS` when Task 20's maximum-length case recorded it (C13-16).
import { decisionOf, readExperimentsDoc } from './decisions.mjs';

const doc = readExperimentsDoc();
const KEYS = [
  'D-NOTIF-STABLE-ID-WA', 'D-NOTIF-GROUP-FLAG-WA', 'D-NOTIF-GROUP-WA', 'D-NOTIF-EDIT-WA', 'D-NOTIF-DELETE-WA',
  'D-NOTIF-REACTION-WA', 'D-NOTIF-MISSED-CALL-WA', 'D-NOTIF-VOICE-NOTE-WA', 'D-OPEN-CHAT-NOTIFIES-WA',
  'D-MUTED-CHAT-NOTIFIES-WA', 'D-WA-LINK-OPENS-BUSINESS', 'D-WA-LINK-TEXT-EXACT', 'D-WA-SEND-ONE-TAP',
  'D-SETVALUE-EXACT-WA', 'D-SETVALUE-ENABLES-SEND-WA', 'D-MAX-TEXT-WA',
];
const RECORDING_KEYS = ['D13-WA-TICKS-READABLE', 'D13-WA-CONTACT-INFO-NUMBER'];

const recordings = process.argv.includes('--recordings');
let missing = 0;
for (const key of recordings ? [...KEYS, ...RECORDING_KEYS] : KEYS) {
  const value = decisionOf(doc, key);
  if (value === '—' || value === 'not-run') missing++;
  console.log(`BRANCH ${key} ${value}`);
}
const linkMax = decisionOf(doc, 'D13-WA-LINK-MAX-CHARS');
if (recordings && linkMax !== '—') console.log(`BRANCH D13-WA-LINK-MAX-CHARS ${linkMax}`);
if (missing > 0) {
  console.log(`${missing} key(s) not recorded: plan 05 experiments 2–5 (D-…) or plan 13 Task 13 (D13-…) first`);
  process.exit(1);
}
```

Run from `v2/`: `node tools/experiments-gate/check-whatsapp-experiments.mjs`

Expected: sixteen `BRANCH …` lines and exit 0. If it exits 1, plan 05's WhatsApp experiments are not recorded yet: stop
and have the owner run them (runbook `v2/docs/runbooks/phone-setup.md`, after the Meta risk acceptance), then start
again. Write the sixteen lines into the task's report: they decide which contingency tasks of part 2 run (each begins
with its condition):

| Recorded | Task |
|---|---|
| `D-WA-LINK-OPENS-BUSINESS` = `no`, or `D-NOTIF-STABLE-ID-WA` = `none` (and, after Task 13, `D13-WA-TICKS-READABLE` = `no`) | Task 16 (stop: WhatsApp stays human-only) |
| `D-WA-LINK-TEXT-EXACT` = `no` | Task 17 |
| `D-WA-SEND-ONE-TAP` = `no` | Task 18 |
| `D-MAX-TEXT-WA` below `4096` (or, after Task 20, `D13-WA-LINK-MAX-CHARS` recorded) | Task 19 |
| `D13-WA-CONTACT-INFO-NUMBER` = `no` (after Task 13) | no task: the runner already fails closed — a reply to a **saved** contact (header shows a name) cannot be proven by number and settles `FAILED{false, RECIPIENT_MISMATCH}` with zero taps, and a saved contact whose notification key carries no number stays `WEAK_IDENTITY` (human-only); unsaved contacts (header shows the number) are answered as usual. Task 13 Step 5 records it as a Concern and Task 22's runbook tells the owner |

`D-NOTIF-GROUP-FLAG-WA`, `D-NOTIF-{EDIT,DELETE,REACTION,MISSED-CALL,VOICE-NOTE}-WA`, `D-NOTIF-GROUP-WA`,
`D-OPEN-CHAT-NOTIFIES-WA` and `D-MUTED-CHAT-NOTIFIES-WA` need no task: they decide which notification steps of the
recording catalogue (Task 4) produce a record (a `no-record` case is listed under `unrecorded` in the manifest) and the
`WaNotificationSpec` fields the executor fills in Task 14; `D-SETVALUE-*-WA` matter only under Task 17.

- [ ] **Step 1: Write the failing tests**

`v2/libs/test-kit/src/arch/personal-data.messaging-ids.spec.ts`:

```ts
// v2/libs/test-kit/src/arch/personal-data.messaging-ids.spec.ts — plan 13 C13-13 (D337: the messaging-id clause): what
// the WhatsApp number rule of the recorder's sanitiser writes passes the scanner, and what it would have left unmasked
// does not. Every realistic value is assembled at run time (rule 13 scans this file too).
import { findPersonalData } from './personal-data';

const RESERVED = ['90500', '0000002'].join('');
const UNRESERVED = ['90500', '1234567'].join('');                // the unassigned prefix 500, outside the reserved block
const DOMAIN = ['s', 'example', 'invalid'].join('.');

describe('messaging ids (plan 13 C13-13)', () => {
  it('a reserved number or a masked id before @ is not an address', () => {
    expect(findPersonalData(`${RESERVED}@${DOMAIN}`)).toEqual([]);
    expect(findPersonalData(`${RESERVED}-0000000001@${DOMAIN}`)).toEqual([]);
    expect(findPersonalData(`${'0'.repeat(15)}2@${DOMAIN}`)).toEqual([]);
  });

  it('any other number before @ still is', () => {
    expect(findPersonalData(`${UNRESERVED}@${DOMAIN}`).map((f) => f.kind)).toEqual(['email']);
    expect(findPersonalData(`${RESERVED}-1612345678@${DOMAIN}`).map((f) => f.kind)).toEqual(['email']);
  });
});
```

`v2/services/phone/test/setup/plan13-setup.spec.ts`:

```ts
// v2/services/phone/test/setup/plan13-setup.spec.ts — plan 13's experiment gate (PLAN-RULES 17) on plan 12's shared
// decision reader (D337): sixteen WhatsApp keys, the two D13- lines with --recordings, the newest recorded line wins.
import { spawnSync } from 'node:child_process';
import { mkdtempSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

const GATE = join(__dirname, '..', '..', '..', '..', 'tools', 'experiments-gate', 'check-whatsapp-experiments.mjs');

function gate(lines: readonly string[], ...args: string[]): { status: number | null; out: string } {
  const dir = mkdtempSync(join(tmpdir(), 'plan13-gate-'));
  const doc = join(dir, 'device-experiments.md');
  writeFileSync(doc, ['# Device experiments', '', ...lines, ''].join('\n'));
  const r = spawnSync(process.execPath, [GATE, ...args], { env: { ...process.env, DEVICE_EXPERIMENTS_MD: doc }, encoding: 'utf8' });
  return { status: r.status, out: r.stdout };
}
const line = (k: string, v: string): string => `- \`${k}\`: \`${v}\``;
const RECORDED: Record<string, string> = {
  'D-NOTIF-STABLE-ID-WA': 'shortcut', 'D-NOTIF-GROUP-FLAG-WA': 'isGroupConversation', 'D-NOTIF-GROUP-WA': 'record',
  'D-NOTIF-EDIT-WA': 'record', 'D-NOTIF-DELETE-WA': 'record', 'D-NOTIF-REACTION-WA': 'record', 'D-NOTIF-MISSED-CALL-WA': 'record',
  'D-NOTIF-VOICE-NOTE-WA': 'record', 'D-OPEN-CHAT-NOTIFIES-WA': 'no', 'D-MUTED-CHAT-NOTIFIES-WA': 'no',
  'D-WA-LINK-OPENS-BUSINESS': 'yes', 'D-WA-LINK-TEXT-EXACT': 'yes', 'D-WA-SEND-ONE-TAP': 'yes',
  'D-SETVALUE-EXACT-WA': 'yes', 'D-SETVALUE-ENABLES-SEND-WA': 'yes', 'D-MAX-TEXT-WA': '4096',
};
const all = Object.entries(RECORDED).map(([k, v]) => line(k, v));

describe('plan 13 experiment gate', () => {
  it('prints the sixteen WhatsApp branches and passes when all are recorded', () => {
    const r = gate(all);
    expect(r.status).toBe(0);
    expect(r.out.match(/^BRANCH /gm)).toHaveLength(16);
    expect(r.out).toContain('BRANCH D-WA-LINK-OPENS-BUSINESS yes\n');
  });

  it('fails while a key is missing, and with --recordings while the D13- lines are missing', () => {
    expect(gate(all.slice(1)).status).toBe(1);
    expect(gate(all, '--recordings').status).toBe(1);
    const r = gate([...all, line('D13-WA-TICKS-READABLE', 'yes'), line('D13-WA-CONTACT-INFO-NUMBER', 'no')], '--recordings');
    expect(r.status).toBe(0);
    expect(r.out.match(/^BRANCH /gm)).toHaveLength(18);
    expect(r.out).not.toContain('D13-WA-LINK-MAX-CHARS');
  });

  it('an experiment run twice: the newer value wins over the earlier block (exp5 plain, then --newline)', () => {
    const r = gate([...all.filter((l) => !l.includes('D-MAX-TEXT-WA') && !l.includes('D-SETVALUE-EXACT-WA')),
      '## Experiment 5', line('D-SETVALUE-EXACT-WA', 'not-run'), line('D-MAX-TEXT-WA', '4096'),
      '## Experiment 5 (--newline)', line('D-SETVALUE-EXACT-WA', 'no'), line('D-MAX-TEXT-WA', '3000')]);
    expect(r.status).toBe(0);
    expect(r.out).toContain('BRANCH D-SETVALUE-EXACT-WA no\n');
    expect(r.out).toContain('BRANCH D-MAX-TEXT-WA 3000\n');
  });

  it('prints the wa.me limit Task 20 recorded (C13-16)', () => {
    const r = gate([...all, line('D13-WA-TICKS-READABLE', 'yes'), line('D13-WA-CONTACT-INFO-NUMBER', 'yes'), line('D13-WA-LINK-MAX-CHARS', '2000')], '--recordings');
    expect(r.out).toContain('BRANCH D13-WA-LINK-MAX-CHARS 2000\n');
  });
});
```

- [ ] **Step 2: Run them and see them fail**

Run from `v2/`: `pnpm --filter @jeeta/test-kit exec jest --config jest.config.cjs src/arch/personal-data.messaging-ids.spec.ts; pnpm --filter @jeeta/phone exec jest --config jest.config.cjs test/setup/plan13-setup.spec.ts`
Expected: FAIL — the scanner's first case with `expect(received).toEqual(expected)` (the reserved JID is reported as
`email`). The gate suite already passes (`4 passed`): the gate was created in Step 0, because it decides which tasks
run before anything else is built; the suite pins its behaviour on plan 12's reader.

- [ ] **Step 3: Implement**

`v2/libs/test-kit/src/arch/personal-data.ts` — one edit, before → after. Before the line
`function personalSpans(text: string): Span[] {` insert:

```ts
/** Plan 13 C13-13: a messaging id ("<digits>@…", a group's "<digits>-<digits>@…") whose every part is a reserved
 *  number or a masked id ("0…0" ending in at most three digits) — what the recorder's WhatsApp number rule writes. */
const isReservedMessagingId = (local: string): boolean =>
  /^\d+(?:-\d+)?$/.test(local) && local.split('-').every((part) => RESERVED_PHONE_RES.some((r) => r.test(part)) || /^0+\d{0,3}$/.test(part));

```

and inside `personalSpans`, replace

```ts
    if (RESERVED_DOMAIN_RE.test(domain)) continue;
    spans.push({ kind: 'email', start: m.index ?? 0, end: (m.index ?? 0) + m[0].length, match: m[0], key: m[0].toLowerCase() });
```

with

```ts
    if (RESERVED_DOMAIN_RE.test(domain)) continue;
    const local = m[0].slice(0, m[0].lastIndexOf('@'));
    if (isReservedMessagingId(local)) continue;
    spans.push({ kind: 'email', start: m.index ?? 0, end: (m.index ?? 0) + m[0].length, match: m[0], key: m[0].toLowerCase() });
```

Plan 12's change to `longTextRuns` (a masked word is not natural language) stays as it is.

- [ ] **Step 4: Run them and see them pass**

Run from `v2/`:

```bash
pnpm --filter @jeeta/test-kit exec jest --config jest.config.cjs src/arch
pnpm --filter @jeeta/phone exec jest --config jest.config.cjs test/setup
pnpm arch:test
pnpm scan:test-data
```

Expected: the test-kit suites pass (plan 01c's `personal-data.spec.ts` and plan 12's masked-word case unchanged and
green, `2 passed` in the new file); `plan13-setup.spec.ts` `4 passed` next to plans 11's and 12's set-up suites; the
architecture lane passes (rule 13 over the tree); the scan prints nothing and exits 0.

- [ ] **Step 5: Commit**

Run from the repository root:

```bash
git add v2/tools/experiments-gate/check-whatsapp-experiments.mjs v2/libs/test-kit/src/arch/personal-data.ts \
  v2/libs/test-kit/src/arch/personal-data.messaging-ids.spec.ts v2/services/phone/test/setup/plan13-setup.spec.ts \
  && git commit -m "feat(v2-test-kit): read messaging ids as sanitised, and gate plan 13 on the WhatsApp experiments"
```

### Task 2: WhatsApp's number rule in the recorder's sanitiser — reserved numbers of the same shape, messaging ids

**Files:**
- Create: `v2/experiments/phone/src/rec/phones.ts`
- Modify: `v2/experiments/phone/src/rec/sanitise-fixture.ts` (plan 12 Task 11)
- Test: `v2/experiments/phone/src/rec/sanitise-fixture.numbers.spec.ts`

**Interfaces:**
- Consumes: plan 12 Task 11 — `SanitisePolicy`, `policyFor(ids, approved)`, `replaceIdentities(v, p)`, `freeSegments(v, p)`, `sanitiseLabel(v, p)`, `maskText(v)`, `sanitiseUiXml(xml, p)`, `uiLabelCandidates(xml, p)`, `Aliases`, `splitNotificationRecords(dump)`, `sanitiseNotificationRecord(r, p, aliases)`, `sanitiseNotificationRecords(records, p, aliases)`, `notificationLabelCandidates(records, p)`, `KEEP_RE` (`v2/experiments/phone/src/rec/sanitise-fixture.ts`).
- Produces: `type SpanKind = 'phone' | 'id-part' | 'long-id'`; `interface PhoneSpan { start: number; end: number; match: string; digits: string; kind: SpanKind }`; `findPhones(text: string): PhoneSpan[]`; `isReservedDigits(digits: string): boolean`; `class ReservedPhoneMap { constructor(fixed?: ReadonlyArray<{ number: string; slot: number }>); replacementDigits(digits: string): string; opaqueId(digits: string): string; replaceMatch(match: string, digits: string): string }`; `replacePhones(text: string, map: ReservedPhoneMap): { text: string; replaced: number }`; `reservedE164(slot: number): string` (all in `rec/phones.ts`); `SanitisePolicy.numbers?: ReservedPhoneMap`; `policyFor(ids, approved, numbers?: ReservedPhoneMap)`.

Spec §10.6 (no real number, name or message in the public repository), §13.2 rule 13; contracts §6.5(i)
"Recording sessions" and D323: recordings have one toolkit, plan 12's, and WhatsApp adds only its number rule to the
deny-by-default sanitiser. A WhatsApp recording shows numbers where Instagram shows usernames: the chat header of an
unsaved contact, the contact-info screen, the "… isn't on WhatsApp." dialog and every notification id
(`<digits>@s.whatsapp.net`, a group's `<creator>-<n>@g.us`). Masking them (`*00 000 …`) would destroy what the
driver must read (the identity of an unsaved contact, C13-3's thread key), so under a policy with `numbers` every
phone-shaped run becomes a **reserved number of the same shape** (D249) — the same original always the same
replacement: slot 01 = the run's own account, 02 = its counterpart, 99 = `+905000000099`, others 10, 11, … — before
anything is masked; reserved numbers and masked id parts (`0…0NNN`) are kept verbatim; a messaging id in the notification
header keeps its shape instead of becoming an alias. Identities and numbers are replaced before the operator sees a
label candidate, so no real number reaches the terminal. Without `numbers` (plan 12's Instagram policy) nothing
changes. Plan 05's `lib/sanitize.ts` is not reused: it masks experiment reports and keeps no app wording or
reserved number, so a driver could not be derived from its output. All realistic values in the test are assembled at
run time from the unassigned prefix 500 outside the reserved block (plan 01c, rule 13).

- [ ] **Step 1: Write the failing test**

`v2/experiments/phone/src/rec/sanitise-fixture.numbers.spec.ts`:

```ts
// v2/experiments/phone/src/rec/sanitise-fixture.numbers.spec.ts — plan 13's number rule in the recorder's sanitiser
// (contracts §6.5(i), D249, D323; spec §10.6). The raw inputs are assembled at run time from numbers in the unassigned
// prefix 500 outside the reserved 00–99 block (plan 01c rule 13), never committed.
import { findPhones, isReservedDigits, ReservedPhoneMap, replacePhones, reservedE164 } from './phones';
import {
  Aliases, freeSegments, notificationLabelCandidates, policyFor, sanitiseLabel, sanitiseNotificationRecords, sanitiseUiXml,
  splitNotificationRecords, uiLabelCandidates,
} from './sanitise-fixture';

const SELF = ['+90', '500', '123', '45', '01'].join(' ');          // the recording's own account
const PEER = ['+90', '500', '123', '45', '02'].join(' ');          // its counterpart (the probe)
const OTHER = ['0500', '123', '45', '03'].join(' ');               // a third number, national form
const PEER_DIGITS = PEER.replace(/\D/g, '');
const TOKEN = 'JRC-0a1b2c3d-04';
const NO_IDS = { selfUsername: '', selfName: '', peerUsername: '', peerName: '' };
const map = (): ReservedPhoneMap => new ReservedPhoneMap([{ number: SELF, slot: 1 }, { number: PEER, slot: 2 }, { number: reservedE164(99), slot: 99 }]);

describe('phones (spec §10.6: the same shape, a reserved number)', () => {
  it('finds international, national, bare and messaging-id shapes, and maps each original to one reserved number', () => {
    const text = `a ${PEER} b ${OTHER} c ${PEER_DIGITS}@s.example.invalid d ${PEER_DIGITS.slice(2)}`;
    expect(findPhones(text).map((p) => p.digits)).toEqual([PEER_DIGITS, OTHER.replace(/\D/g, ''), PEER_DIGITS, PEER_DIGITS.slice(2)]);
    const r = replacePhones(text, map());
    expect(r.text).toBe('a +90 500 000 00 02 b 0500 000 00 10 c 905000000002@s.example.invalid d 5000000002');
    expect(r.replaced).toBe(4);
    expect(reservedE164(2)).toBe('+905000000002');
    expect(replacePhones(r.text, map()).text).toBe(r.text);                // reserved numbers are never replaced again
  });

  it('a messaging id keeps its shape: the number reserved, a group id\'s second part and an opaque id masked', () => {
    const creator = ['90', '500', '123', '45', '04'].join('');
    const opaque = ['120363', '012345678901'].join('');
    const r = replacePhones(`tag=${creator}-1612345678@g.example.invalid key=${opaque}@g.example.invalid`, map());
    expect(r.text).toBe('tag=905000000010-0000000001@g.example.invalid key=000000000000000002@g.example.invalid');
    expect(findPhones(r.text).every((s) => isReservedDigits(s.digits))).toBe(true);
  });

  it('leaves times, bounds and counters alone', () => {
    const text = 'time=1790935200000, bounds="[0,84][1080,2310]" when=1790935260000 id=12345';
    expect(replacePhones(text, map()).text).toBe(text);
  });
});

describe('the number rule in sanitiseLabel (a policy with numbers)', () => {
  it('keeps reserved numbers and tokens, masks every other text, and offers the operator no number to approve', () => {
    const p = policyFor(NO_IDS, ["isn't on WhatsApp."], map());
    expect(sanitiseLabel(`Ayşe Kaya ${PEER}`, p)).toBe('Xxxx Xxxx +90 500 000 00 02');
    expect(sanitiseLabel(`${OTHER} isn't on WhatsApp.`, p)).toBe("0500 000 00 10 isn't on WhatsApp.");
    expect(sanitiseLabel(`Siparişim nerede ${TOKEN}`, p)).toBe(`Xxxxxxxxx xxxxxx ${TOKEN}`);
    expect(freeSegments(`Call ${PEER}`, p)).toEqual(['Call']);
  });

  it('without the number rule (the Instagram policy) a number is masked like any text', () => {
    expect(sanitiseLabel(`Ara ${PEER}`, policyFor(NO_IDS, []))).toBe('Xxx *00 000 000 00 00');
  });
});

describe('a WhatsApp-shaped UI dump', () => {
  const raw = [
    "<?xml version='1.0' encoding='UTF-8' standalone='yes' ?>",
    '<hierarchy index="0" class="hierarchy" rotation="0" width="1080" height="2400">',
    `<android.widget.TextView index="0" package="com.whatsapp.w4b" class="android.widget.TextView" text="${PEER}" resource-id="com.whatsapp.w4b:id/syn_title" bounds="[0,84][1080,231]" />`,
    `<android.widget.TextView index="1" package="com.whatsapp.w4b" class="android.widget.TextView" text="Ayşe Yılmaz" content-desc="Call ${PEER}" resource-id="com.whatsapp.w4b:id/syn_name" bounds="[0,231][1080,331]" />`,
    `<android.widget.TextView index="2" package="com.whatsapp.w4b" class="android.widget.TextView" text="${TOKEN}" resource-id="com.whatsapp.w4b:id/syn_text" bounds="[0,331][900,431]" />`,
    '<android.widget.ImageButton index="3" package="com.whatsapp.w4b" class="android.widget.ImageButton" text="" content-desc="Send" resource-id="com.whatsapp.w4b:id/syn_send" bounds="[900,2100][1080,2300]" />',
    '</hierarchy>',
  ].join('\n');

  it('keeps the reserved header number, the token and the approved wording; masks the name; offers no number', () => {
    const p = policyFor(NO_IDS, ['Send', 'Call'], map());
    const out = sanitiseUiXml(raw, p);
    expect(out).toContain('text="+90 500 000 00 02"');
    expect(out).toContain('text="Xxxx Xxxxxx" content-desc="Call +90 500 000 00 02"');
    expect(out).toContain(`text="${TOKEN}"`);
    expect(out).toContain('content-desc="Send"');
    expect(out).not.toMatch(/123 45|Ayşe|Yılmaz/);
    expect(uiLabelCandidates(raw, policyFor(NO_IDS, [], map()))).toEqual(['Ayşe Yılmaz', 'Call', 'Send']);
  });
});

describe('a WhatsApp-shaped notification dump', () => {
  const dump = [
    "Current Notification Manager state (filtered to 'com.whatsapp'):",
    '  Notification List:',
    `    NotificationRecord(0x0a1b2c3d: pkg=com.whatsapp.w4b user=UserHandle{0} id=7 tag=${PEER_DIGITS}@s.example.invalid importance=4 key=0|com.whatsapp.w4b|7|${PEER_DIGITS}@s.example.invalid|10123: Notification(channel=msgs shortcut=x contentView=null))`,
    '      uid=10123 userId=0',
    `      shortcut=${PEER_DIGITS}@s.example.invalid found valid? true`,
    '      flags=0x8',
    '      android.title=String (Ayşe Yılmaz)',
    `      android.text=String (Merhaba ${TOKEN})`,
    '      android.isGroupConversation=Boolean (false)',
    `      [0] Bundle[{sender=Ayşe Yılmaz, text=Merhaba ${TOKEN}, time=1790935200000}]`,
  ].join('\n');

  it('keeps the messaging ids in shape with the number reserved, masks titles, texts and senders, keeps the token', () => {
    const text = sanitiseNotificationRecords(splitNotificationRecords(dump), policyFor(NO_IDS, [], map()), new Aliases());
    expect(text).toContain('pkg=com.whatsapp.w4b user=UserHandle{0} id=k1 tag=905000000002@s.example.invalid key=0|com.whatsapp.w4b|k1|905000000002@s.example.invalid|0: Notification(channel=msgs))');
    expect(text).toContain('shortcut=905000000002@s.example.invalid found valid? true');
    expect(text).toContain('android.title=String (Xxxx Xxxxxx)');
    expect(text).toContain(`android.text=String (Xxxxxxx ${TOKEN})`);
    expect(text).toContain(`[0] Bundle[{sender=Xxxx Xxxxxx, text=Xxxxxxx ${TOKEN}, time=1790935200000}]`);
    expect(text).not.toMatch(/Ayşe|Merhaba|123/);
    expect(notificationLabelCandidates(splitNotificationRecords(dump), policyFor(NO_IDS, [], map()))).toEqual(['Ayşe Yılmaz', 'Merhaba']);
  });

  it('without the number rule the same ids become aliases (Instagram)', () => {
    const text = sanitiseNotificationRecords(splitNotificationRecords(dump), policyFor(NO_IDS, []), new Aliases());
    expect(text).toContain('tag=k2 key=0|com.whatsapp.w4b|k1|k2|0');
    expect(text).not.toContain('@s.example.invalid');
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run from `v2/`: `pnpm --filter @jeeta/phone-experiments exec jest --config jest.config.cjs src/rec/sanitise-fixture.numbers.spec.ts`
Expected: FAIL with `Cannot find module './phones' from 'src/rec/sanitise-fixture.numbers.spec.ts'`.

- [ ] **Step 3: Implement**

`v2/experiments/phone/src/rec/phones.ts`:

```ts
// v2/experiments/phone/src/rec/phones.ts — WhatsApp's number rule for the recorder's sanitiser (plan 13; contracts
// §6.5(i) "Recording sessions", D323): a recording that leaves the machine holds no real phone number. Every
// phone-shaped run is replaced by a reserved number (D249) with the same digit count, so the shapes the WhatsApp parsers
// read (a header "+90 5xx …", a notification id "<digits>@…") survive. Pure: no IO, no clock.

/** The shapes the repository's test-data scanner (plan 01c, rule 13) treats as phone numbers, plus the number in a
 *  messaging id ("<8–15 digits>@…" for a person, "<8–15 digits>-<digits>@…" for a group its creator made), which the
 *  notification shortcuts, tags and keys of messaging apps carry. */
const PHONE_RES: readonly RegExp[] = [
  /(?<![\w+])\+\d[\d ().-]{6,22}\d(?!\d)/g,                    // international, with +
  /(?<![\w+.:-])00[1-9][\d ().-]{5,21}\d(?!\d)/g,              // international, with 00
  /(?<![\w+])0 ?5\d{2}[ -]?\d{3}[ -]?\d{2}[ -]?\d{2}(?!\d)/g,  // Turkish mobile, national form
  /(?<![\w+.:/-])(?:90)?5\d{9}(?![\w.:-])/g,                    // Turkish mobile, bare digits
  /(?<![\w+.-])\d{8,15}(?=(?:-\d{6,})?@[A-Za-z])/g,             // a messaging id's number
  /(?<=\bwa\.me\/)\d{8,15}(?!\d)/g,                             // a wa.me link
  /(?<=\btel:\+?)\d{8,15}(?!\d)/g,                              // a tel: URI
];
export type SpanKind = 'phone' | 'id-part' | 'long-id';
/** The other numeric parts of a messaging id: a group id's second part, an opaque id of 16 or more digits. */
const ID_RES: ReadonlyArray<readonly [RegExp, SpanKind]> = [
  [/(?<=\d-)\d{6,}(?=@[A-Za-z])/g, 'id-part'],
  [/(?<![\w+.-])\d{16,}(?=@[A-Za-z])/g, 'long-id'],
];
export interface PhoneSpan { start: number; end: number; match: string; digits: string; kind: SpanKind }

/** Every phone-shaped run and messaging-id part of `text`, left to right, without overlaps (the longer span wins). */
export function findPhones(text: string): PhoneSpan[] {
  const spans: PhoneSpan[] = [];
  for (const re of PHONE_RES) {
    for (const m of text.matchAll(re)) {
      const digits = m[0].replace(/\D/g, '');
      if (digits.length < 8 || digits.length > 15) continue;
      const start = m.index ?? 0;
      spans.push({ start, end: start + m[0].length, match: m[0], digits, kind: 'phone' });
    }
  }
  for (const [re, kind] of ID_RES) {
    for (const m of text.matchAll(re)) {
      const start = m.index ?? 0;
      spans.push({ start, end: start + m[0].length, match: m[0], digits: m[0], kind });
    }
  }
  spans.sort((a, b) => a.start - b.start || b.end - a.end);
  const out: PhoneSpan[] = [];
  for (const s of spans) {
    const last = out[out.length - 1];
    if (last !== undefined && s.start < last.end) continue;
    out.push(s);
  }
  return out;
}

/** The national significant number of a Turkish mobile (10 digits, '5…'), else null. */
function trNational(digits: string): string | null {
  let d = digits;
  if (d.length === 14 && d.startsWith('0090')) d = d.slice(4);
  else if (d.length === 12 && d.startsWith('90')) d = d.slice(2);
  else if (d.length === 11 && d.startsWith('0')) d = d.slice(1);
  return d.length === 10 && d.startsWith('5') ? d : null;
}

const pad = (n: number, w: number): string => String(n).padStart(w, '0');

/** Digits that are a reserved number (D249: +90 500 000 00 00–99 in any of its Turkish forms, +44 7700 900000–900999)
 *  or a masked messaging-id part (`0…0` ending in at most three other digits) — what the sanitiser keeps verbatim. */
export function isReservedDigits(digits: string): boolean {
  return /^(?:0090|90|0)?50000000\d{2}$/.test(digits) || /^(?:44)?7700900\d{3}$/.test(digits) || /^0+\d{0,3}$/.test(digits);
}

/**
 * Maps every distinct number to one reserved number (D249), the same original always to the same replacement. `fixed`
 * pins known identities to fixed slots (the recording's own account → 01, its counterpart → 02, the unassigned number
 * → 99), so tests and manifests can name them; other numbers take 10, 11, …
 */
export class ReservedPhoneMap {
  private readonly slots = new Map<string, number>();
  private next = 10;
  private readonly ids = new Map<string, string>();

  constructor(fixed: ReadonlyArray<{ number: string; slot: number }> = []) {
    for (const f of fixed) this.slots.set(this.keyOf(f.number.replace(/\D/g, '')), f.slot);
  }

  private keyOf(digits: string): string {
    return trNational(digits) ?? digits.replace(/^00/, '');
  }

  private slotOf(digits: string): number {
    const key = this.keyOf(digits);
    const known = this.slots.get(key);
    if (known !== undefined) return known;
    const slot = this.next++;
    this.slots.set(key, slot);
    return slot;
  }

  /** The reserved digits for `digits`, with the same count and national/international shape when Turkish. */
  replacementDigits(digits: string): string {
    if (isReservedDigits(digits)) return digits;                        // already reserved (a second pass changes nothing)
    const slot = this.slotOf(digits);
    const national = trNational(digits);
    if (national !== null && slot <= 99) {
      const reserved = `50000000${pad(slot, 2)}`;
      if (digits.length === 14) return `0090${reserved}`;
      if (digits.length === 12) return `90${reserved}`;
      if (digits.length === 11) return `0${reserved}`;
      return reserved;
    }
    return `447700900${pad(slot % 1000, 3)}`;
  }

  /** A messaging id's non-phone part: zeros of the same length ending in a counter, the same original always to the
   *  same replacement (plan 01c's scanner reads `0…0NNN` as a masked id, contracts §3.8). */
  opaqueId(digits: string): string {
    if (/^0+\d{0,3}$/.test(digits)) return digits;
    const known = this.ids.get(digits);
    if (known !== undefined) return known;
    const id = pad(this.ids.size + 1, Math.max(digits.length, 3));
    this.ids.set(digits, id);
    return id;
  }

  /** Writes the replacement digits into the original's digit positions (separators kept) when the counts agree;
   *  otherwise the replacement in compact form, with a leading '+' when the original had one. */
  replaceMatch(match: string, digits: string): string {
    const r = this.replacementDigits(digits);
    if (r.length !== digits.length) return `${match.trimStart().startsWith('+') ? '+' : ''}${r}`;
    let i = 0;
    return match.replace(/\d/g, () => r[i++] ?? '0');
  }
}

/** `text` with every phone-shaped run and messaging-id part replaced through `map`. */
export function replacePhones(text: string, map: ReservedPhoneMap): { text: string; replaced: number } {
  const spans = findPhones(text);
  if (spans.length === 0) return { text, replaced: 0 };
  let out = '';
  let last = 0;
  for (const s of spans) {
    out += text.slice(last, s.start) + (s.kind === 'phone' ? map.replaceMatch(s.match, s.digits) : map.opaqueId(s.digits));
    last = s.end;
  }
  return { text: out + text.slice(last), replaced: spans.length };
}

/** A reserved number in E.164, for tests and manifests: slot 1 → +905000000001. */
export const reservedE164 = (slot: number): string => `+9050000000${pad(slot, 2)}`;
```

`v2/experiments/phone/src/rec/sanitise-fixture.ts` (plan 12 Task 11) — eight edits, each before → after:

1. Replace

```ts
// Every attribute outside the structural allow-list is dropped. Raw input never leaves the machine (runDir raw/).
```

   with

```ts
// Every attribute outside the structural allow-list is dropped. Raw input never leaves the machine (runDir raw/).
// WhatsApp (plan 13): a policy with `numbers` replaces every phone-shaped run by a reserved number of the same shape
// (phones.ts) before anything is masked, keeps reserved numbers verbatim, and keeps the shape of a messaging id
// `<digits>[-<digits>]@<domain>` in the notification header instead of aliasing it (contracts §6.5(i), D323).
import { findPhones, isReservedDigits, replacePhones, type ReservedPhoneMap } from './phones';
```

2. In `interface SanitisePolicy`, replace

```ts
  /** Text segments (trimmed, after identity replacement) the operator approved as the app's own wording. */
  approved: ReadonlySet<string>;
}
```

   with

```ts
  /** Text segments (trimmed, after identity replacement) the operator approved as the app's own wording. */
  approved: ReadonlySet<string>;
  /** Plan 13 (WhatsApp): every phone-shaped run becomes a reserved number of the same shape (slot 01 = the run's own
   *  account, 02 = its counterpart, 99 = +905000000099, others 10, 11, …); reserved numbers are kept, never masked. */
  numbers?: ReservedPhoneMap;
}
```

3. Replace the first line of `policyFor`

```ts
export function policyFor(ids: RealIdentities, approved: Iterable<string>): SanitisePolicy {
  const pairs = [
```

   with

```ts
export function policyFor(ids: RealIdentities, approved: Iterable<string>, numbers?: ReservedPhoneMap): SanitisePolicy {
  const pairs = [
```

4. and its `return` statement

```ts
  return { identities: pairs.sort((a, b) => b.real.length - a.real.length), approved: new Set(approved) };
}
```

   with

```ts
  return {
    identities: pairs.sort((a, b) => b.real.length - a.real.length), approved: new Set(approved),
    ...(numbers === undefined ? {} : { numbers }),
  };
}
```

5. In `replaceIdentities`, replace

```ts
export function replaceIdentities(value: string, p: SanitisePolicy): string {
  let out = value;
```

   with

```ts
export function replaceIdentities(value: string, p: SanitisePolicy): string {
  let out = p.numbers === undefined ? value : replacePhones(value, p.numbers).text;
```

6. Replace `freeSegments` and `sanitiseLabel`

```ts
/** The parts of a label that are neither a token nor a placeholder (what the operator may approve). */
export function freeSegments(value: string, p: SanitisePolicy): string[] {
  return replaceIdentities(value, p).split(KEEP_RE).filter((_, i) => i % 2 === 0).map((s) => s.trim()).filter((s) => s !== '');
}

export function sanitiseLabel(value: string, p: SanitisePolicy): string {
  if (value === '') return '';
  return replaceIdentities(value, p).split(KEEP_RE)
    .map((part, i) => (i % 2 === 1 || part.trim() === '' || p.approved.has(part.trim()) ? part : maskText(part))).join('');
}
```

   with

```ts
/** `value` (identities already replaced) cut into [free, kept, free, kept, …, free]: kept are the run's tokens, the
 *  placeholders and — under a WhatsApp number rule — the reserved numbers and masked messaging-id parts. */
function keepSplit(value: string, p: SanitisePolicy): string[] {
  if (p.numbers === undefined) return value.split(KEEP_RE);
  const spans: Array<[number, number]> = [];
  for (const m of value.matchAll(new RegExp(KEEP_RE.source, 'g'))) spans.push([m.index ?? 0, (m.index ?? 0) + m[0].length]);
  for (const s of findPhones(value)) if (isReservedDigits(s.digits)) spans.push([s.start, s.end]);
  spans.sort((a, b) => a[0] - b[0] || b[1] - a[1]);
  const out: string[] = [];
  let last = 0;
  for (const [start, end] of spans) {
    if (start < last) continue;
    out.push(value.slice(last, start), value.slice(start, end));
    last = end;
  }
  out.push(value.slice(last));
  return out;
}

/** The parts of a label that are neither a token, a placeholder nor a reserved number (what the operator may approve). */
export function freeSegments(value: string, p: SanitisePolicy): string[] {
  return keepSplit(replaceIdentities(value, p), p).filter((_, i) => i % 2 === 0).map((s) => s.trim()).filter((s) => s !== '');
}

export function sanitiseLabel(value: string, p: SanitisePolicy): string {
  if (value === '') return '';
  return keepSplit(replaceIdentities(value, p), p)
    .map((part, i) => (i % 2 === 1 || part.trim() === '' || p.approved.has(part.trim()) ? part : maskText(part))).join('');
}
```

7. Replace the head of `sanitiseNotificationRecord`

```ts
export function sanitiseNotificationRecord(r: RawNotificationRecord, p: SanitisePolicy, aliases: Aliases): string[] {
  const h = r.header;
  const pkg = /^pkg=(\S+)/.exec(h)?.[1] ?? '';
  const user = /user=UserHandle\{(-?\d+)\}/.exec(h)?.[1] ?? '0';
  const id = aliases.of(/ id=(\S+) /.exec(h)?.[1] ?? '');
  const tag = aliases.of(/ tag=(\S+) /.exec(h)?.[1] ?? 'null');
  const keyParts = (/ key=(\S+?): Notification\(/.exec(h)?.[1] ?? '').split('|');
  const key = `${user}|${pkg}|${aliases.of(keyParts[2] ?? '')}|${aliases.of(keyParts[3] ?? 'null')}|0`;
```

   with

```ts
/** A WhatsApp messaging id ("<digits>@s.whatsapp.net", a group's "<digits>-<digits>@g.us"). */
const MESSAGING_ID_RE = /^\d+(?:-\d+)?@[A-Za-z][\w.-]*$/;

export function sanitiseNotificationRecord(r: RawNotificationRecord, p: SanitisePolicy, aliases: Aliases): string[] {
  const h = r.header;
  // Plan 13: under the number rule a messaging id keeps its shape with its number reserved (the WhatsApp thread key is
  // derived from it, contracts §6.5(e)); every other id becomes an alias as for Instagram.
  const idOf = (v: string): string => (p.numbers !== undefined && MESSAGING_ID_RE.test(v) ? replacePhones(v, p.numbers).text : aliases.of(v));
  const pkg = /^pkg=(\S+)/.exec(h)?.[1] ?? '';
  const user = /user=UserHandle\{(-?\d+)\}/.exec(h)?.[1] ?? '0';
  const id = aliases.of(/ id=(\S+) /.exec(h)?.[1] ?? '');
  const tag = idOf(/ tag=(\S+) /.exec(h)?.[1] ?? 'null');
  const keyParts = (/ key=(\S+?): Notification\(/.exec(h)?.[1] ?? '').split('|');
  const key = `${user}|${pkg}|${aliases.of(keyParts[2] ?? '')}|${idOf(keyParts[3] ?? 'null')}|0`;
```

8. and, in its loop, the shortcut line

```ts
    if (sc) { out.push(`${indent}shortcut=${aliases.of(sc[1] ?? '')} found valid? ${sc[2] ?? 'false'}`); continue; }
```

   with

```ts
    if (sc) { out.push(`${indent}shortcut=${idOf(sc[1] ?? '')} found valid? ${sc[2] ?? 'false'}`); continue; }
```

- [ ] **Step 4: Run it and see it pass**

Run from `v2/`: `pnpm --filter @jeeta/phone-experiments exec jest --config jest.config.cjs src/rec && pnpm exec tsc -b experiments/phone`
Expected: `sanitise-fixture.numbers.spec.ts` `8 passed`; plan 12's `sanitise-fixture.spec.ts` and
`record-instagram.spec.ts` unchanged and green (a policy without `numbers` behaves exactly as before); exit 0.

- [ ] **Step 5: Commit**

Run from the repository root:

```bash
git add v2/experiments/phone/src/rec/phones.ts v2/experiments/phone/src/rec/sanitise-fixture.ts \
  v2/experiments/phone/src/rec/sanitise-fixture.numbers.spec.ts \
  && git commit -m "feat(v2-phone): reserve WhatsApp numbers in the recorder's sanitiser, keeping messaging ids in shape"
```

### Task 3: The WhatsApp driver's data shape and its labels (`wa-spec.ts`, `wa-labels.ts`)

**Files:**
- Create: `v2/services/phone/src/domain/apps/whatsapp/wa-spec.ts`
- Create: `v2/services/phone/src/domain/apps/whatsapp/wa-labels.ts`
- Test: `v2/services/phone/src/domain/apps/whatsapp/wa-labels.spec.ts`

**Interfaces:**
- Consumes: plan 11 Task 7 — `DriverData`, `ScreenRule`, `DialogRule` (`src/domain/apps/driver-data.ts`), `BubbleDelivery` (`src/domain/apps/thread-queue.ts`); `MediaMarker`, `UiSelectorChain` from `@jeeta/contracts`.
- Produces: `WA_PACKAGES = ['com.whatsapp.w4b', 'com.whatsapp'] as const`, `type WaPackage`, `type WaMediaKind`; `WA_DOCUMENTED_RESTRICTION_TEXTS`; `interface WaThreadSpec`, `interface WaChatListSpec`, `interface WaNotificationSpec { keyField: 'shortcut' | 'tag' | 'key' | 'none'; numberPattern: string | null; groupFlag: 'isGroupConversation' | 'not-marked'; groupKeyPattern: string | null; ignoreChannelIds: readonly string[]; callChannelIds: readonly string[]; media: ReadonlyArray<{ kind: WaMediaKind; prefix: string; placeholders: readonly string[] }>; deletedTexts: readonly string[]; reactionPrefixes: readonly string[]; editPrefixes: readonly string[] }`; `interface WhatsAppDriverSpec` (fields below); `toDriverData(s: WhatsAppDriverSpec): DriverData`; `waSpecProblems(s: WhatsAppDriverSpec): string[]`; `cleanLabel(label: string | null): string | null`; `parseTimeLabel(label: string): string | null`; `resolveDayLabel(label: string, dates: WhatsAppDriverSpec['dates'], today: string | null): string | null`; `phoneFromLabel(label: string | null): string | null`; `waDigits(e164: string): string`; `waMeUrl(e164: string, text: string | null): string`.

Spec §7.5 "Sürücüler" (selectors, screen rules, the dialog policy and the queue parser are data per app version;
chains are tried resource id → content description → text → structural), "Gönderim" (`wa.me` with the body),
"Gözlem defteri" (day separators and minute labels are parsed against the device's own date); C13-2. The spec type is
the only shape a WhatsApp driver's data takes; `toDriverData` projects it onto plan 11's `DriverData` (C11-5), and
`waSpecProblems` is the usability check the derivation (Task 8) and the fixture test (Task 14) apply. No value in
this task is a selector: the restriction texts are the ones WhatsApp's help pages name, marked UNVERIFIED until a
recording shows one, and they are only ever matched against app-frame nodes (Task 6 proves it).

- [ ] **Step 1: Write the failing test**

`v2/services/phone/src/domain/apps/whatsapp/wa-labels.spec.ts`:

```ts
// v2/services/phone/src/domain/apps/whatsapp/wa-labels.spec.ts — synthetic labels only.
import { cleanLabel, parseTimeLabel, phoneFromLabel, resolveDayLabel, waMeUrl } from './wa-labels';

const DATES = { today: ['TODAY'], yesterday: ['YESTERDAY'], numericOrder: 'MDY' as const };
const TODAY = '2026-10-07';                                        // a Wednesday

describe('WhatsApp labels (spec §7.5 "tarih ayraçları ayrıştırılarak")', () => {
  it('reads a bubble time in 24 h, in 12 h with a narrow no-break space, and refuses anything else', () => {
    expect(parseTimeLabel('09:05')).toBe('09:05');
    expect(parseTimeLabel('9:05 PM')).toBe('21:05');
    expect(parseTimeLabel('12:30 AM')).toBe('00:30');
    expect(parseTimeLabel('12:30 pm')).toBe('12:30');
    for (const bad of ['25:00', '13:00 PM', 'Yesterday', '']) expect(parseTimeLabel(bad)).toBeNull();
  });

  it('resolves day separators relative to the device-local date of the read', () => {
    expect(resolveDayLabel('TODAY', DATES, TODAY)).toBe('2026-10-07');
    expect(resolveDayLabel('Yesterday', DATES, TODAY)).toBe('2026-10-06');
    expect(resolveDayLabel('MONDAY', DATES, TODAY)).toBe('2026-10-05');
    expect(resolveDayLabel('Wednesday', DATES, TODAY)).toBe('2026-09-30');
    expect(resolveDayLabel('September 24, 2026', DATES, TODAY)).toBe('2026-09-24');
    expect(resolveDayLabel('24 September 2026', DATES, TODAY)).toBe('2026-09-24');
    expect(resolveDayLabel('December 31', DATES, TODAY)).toBe('2025-12-31');
    expect(resolveDayLabel('9/24/26', DATES, TODAY)).toBe('2026-09-24');
    expect(resolveDayLabel('24/9/2026', { ...DATES, numericOrder: 'DMY' }, TODAY)).toBe('2026-09-24');
    expect(resolveDayLabel('TODAY', DATES, null)).toBeNull();
    expect(resolveDayLabel('Mañana', DATES, TODAY)).toBeNull();
    expect(resolveDayLabel('February 30, 2026', DATES, TODAY)).toBeNull();
  });

  it('a title that is only a number is an E.164 identity; a name never is', () => {
    expect(phoneFromLabel('‪+90 500 000 00 02‬')).toBe('+905000000002');
    expect(phoneFromLabel('Kaya')).toBeNull();
    expect(phoneFromLabel('+90 500 KAYA')).toBeNull();
    expect(phoneFromLabel(null)).toBeNull();
    expect(cleanLabel('  a  b ')).toBe('a b');
  });

  it('builds the wa.me link with the body URL-encoded, byte for byte (spec §7.5 "Gönderim")', () => {
    const body = "Merhaba Ayşe; 'tırnak' $(id) & \"x\"\nikinci satır 😀";
    const url = waMeUrl('+905000000002', body);
    expect(url.startsWith('https://wa.me/905000000002?text=')).toBe(true);
    expect(new URL(url).searchParams.get('text')).toBe(body);
    expect(waMeUrl('+905000000002', null)).toBe('https://wa.me/905000000002');
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/domain/apps/whatsapp/wa-labels.spec.ts`
Expected: FAIL with `Cannot find module './wa-labels' from 'src/domain/apps/whatsapp/wa-labels.spec.ts'`.

- [ ] **Step 3: Implement**

`v2/services/phone/src/domain/apps/whatsapp/wa-spec.ts`:

```ts
// v2/services/phone/src/domain/apps/whatsapp/wa-spec.ts — the data of a WhatsApp driver (spec §7.5 "Sürücüler":
// selectors, screen rules, dialog policy and the conversation-queue parser are data per validated app version). Every
// resource id and literal in a WhatsAppDriverSpec is DERIVED from recorded, sanitised dumps (test/recorded/whatsapp/
// derive-wa-spec.ts, run by the generator); none is written by hand. One shape serves WhatsApp Business (the business
// account) and WhatsApp (the probe account).
import type { MediaMarker, UiSelectorChain } from '@jeeta/contracts';
import type { DialogRule, DriverData, ScreenRule } from '../driver-data';
import type { BubbleDelivery } from '../thread-queue';

export const WA_PACKAGES = ['com.whatsapp.w4b', 'com.whatsapp'] as const;
export type WaPackage = (typeof WA_PACKAGES)[number];
export type WaMediaKind = MediaMarker['kind'];

/** Restriction texts WhatsApp's own help pages name (faq.whatsapp.com/717472490411581 "Your account is restricted
 *  right now" / "… may be restricted soon"; /723378546580115 "This phone number can't use WhatsApp"; /1848531392146538
 *  "Temporarily banned"; read 2026-10-02 by the research note im-automation-risk E5–E7). Their exact on-screen wording
 *  is UNVERIFIED until a recording shows one; the classifier matches them lower-case as substrings of app-frame nodes
 *  only (classify-screen.ts), so a customer who writes them halts nothing. */
export const WA_DOCUMENTED_RESTRICTION_TEXTS: readonly string[] = [
  'your account is restricted', 'your account may be restricted', 'can’t use whatsapp', "can't use whatsapp", 'temporarily banned',
];

export interface WaThreadSpec {
  /** The chat header's title node (the contact's name, or the number of an unsaved contact). */
  titleId: string;
  /** A bubble row (one message); several ids when text, media and system rows differ. */
  rowIds: readonly string[];
  /** The message text inside a row, and the caption of a medium. */
  textIds: readonly string[];
  captionIds: readonly string[];
  /** The time label inside a row ("10:45", "10:45 PM"). */
  timeIds: readonly string[];
  /** The delivery icon inside an OUTBOUND row; a row without one is INBOUND. */
  statusIds: readonly string[];
  /** Day separators ("TODAY", "September 24, 2026"). */
  daySeparatorIds: readonly string[];
  /** Nodes that appear only in group chats (the sender's name above an inbound bubble). */
  groupMarkerIds: readonly string[];
  /** The "Read more" node of a long message cut on screen: by resource id, or by its text. */
  readMoreIds: readonly string[];
  readMoreTexts: readonly string[];
  /** A descendant with one of these ids makes the row a medium of that kind. */
  media: ReadonlyArray<{ kind: WaMediaKind; ids: readonly string[] }>;
  /** The texts that replace a deleted message, and the "Edited" label. */
  deletedTexts: readonly string[];
  editedTexts: readonly string[];
}

export interface WaChatListSpec {
  listId: string;
  rowId: string;
  titleId: string;
  previewId: string;
  timeId: string;
  /** The muted-chat icon inside a row (empty: not recorded). */
  mutedIds: readonly string[];
}

export interface WaNotificationSpec {
  /** Experiment 2, D-NOTIF-STABLE-ID-WA: the record field that holds a stable conversation id. */
  keyField: 'shortcut' | 'tag' | 'key' | 'none';
  /** RegExp source with exactly one capture group: the counterparty's digits inside the key field; null when the
   *  recorded ids hold no number. Copied from the recorded (sanitised) notifications, never written from memory. */
  numberPattern: string | null;
  /** D-NOTIF-GROUP-FLAG-WA; with 'not-marked' a record is a group when its key field matches groupKeyPattern. */
  groupFlag: 'isGroupConversation' | 'not-marked';
  groupKeyPattern: string | null;
  /** Channel ids of records that never belong to a conversation (status, …) and of missed calls. */
  ignoreChannelIds: readonly string[];
  callChannelIds: readonly string[];
  /** A message text that starts with `prefix` is a medium; the rest is its caption unless it is a placeholder. */
  media: ReadonlyArray<{ kind: WaMediaKind; prefix: string; placeholders: readonly string[] }>;
  deletedTexts: readonly string[];
  reactionPrefixes: readonly string[];
  editPrefixes: readonly string[];
}

export interface WhatsAppDriverSpec {
  packageName: WaPackage;
  /** The app version the recordings were made with (the version gate validates exactly this one). */
  versionName: string;
  /** Selector chains of the tap and type targets (the Send button lives only in selectors.ts, spec §13.2 rule 8). */
  selectors: { composeField: UiSelectorChain; messageList: UiSelectorChain; chatTitle: UiSelectorChain };
  screens: readonly ScreenRule[];
  dialogs: readonly DialogRule[];
  restrictionTexts: readonly string[];
  loggedOutNotificationTexts: readonly string[];
  notOnWhatsAppTexts: readonly string[];
  /** Every container that shows customer-controlled text (bubbles, list rows, the header, contact info). */
  messageListContainerIds: readonly string[];
  chatPaneResourceId: string | null;
  thread: WaThreadSpec;
  chatList: WaChatListSpec;
  /** The node of the contact-info screen that shows the number (empty: the screen shows none). */
  contactInfoNumberIds: readonly string[];
  /** content-desc of the status icon per delivery state (D13-WA-TICKS-READABLE); a state not recorded is empty. */
  delivery: Readonly<Record<BubbleDelivery, readonly string[]>>;
  dates: { today: readonly string[]; yesterday: readonly string[]; numericOrder: 'MDY' | 'DMY' | null };
  notifications: WaNotificationSpec;
}

/** Plan 11's DriverData view of a WhatsApp spec (the classifier, the dialog policy, the evidence crop). */
export function toDriverData(s: WhatsAppDriverSpec): DriverData {
  return {
    packageName: s.packageName, versionName: s.versionName,
    selectors: { composeField: s.selectors.composeField, messageList: s.selectors.messageList, chatTitle: s.selectors.chatTitle },
    screens: s.screens, dialogs: s.dialogs, restrictionTexts: s.restrictionTexts,
    loggedOutNotificationTexts: s.loggedOutNotificationTexts, notOnWhatsAppTexts: s.notOnWhatsAppTexts,
    messageListContainerIds: s.messageListContainerIds, chatPaneResourceId: s.chatPaneResourceId,
  };
}

/** What makes a spec unusable, in a fixed order (an empty list = usable). */
export function waSpecProblems(s: WhatsAppDriverSpec): string[] {
  const p: string[] = [];
  const need = (ok: boolean, what: string): void => { if (!ok) p.push(what); };
  need(s.selectors.composeField.length > 0, 'selectors.composeField empty');
  need(s.selectors.messageList.length > 0, 'selectors.messageList empty');
  need(s.selectors.chatTitle.length > 0, 'selectors.chatTitle empty');
  need(s.screens.some((r) => r.screenClass === 'CHAT'), 'no CHAT screen rule');
  need(s.screens.some((r) => r.screenClass === 'CHAT_LIST'), 'no CHAT_LIST screen rule');
  need(s.screens.some((r) => r.screenClass === 'CONTACT_INFO'), 'no CONTACT_INFO screen rule');
  need(s.messageListContainerIds.length > 0, 'messageListContainerIds empty');
  need(s.thread.rowIds.length > 0 && s.thread.textIds.length > 0 && s.thread.timeIds.length > 0, 'thread rows, texts or times missing');
  need(s.thread.statusIds.length > 0, 'thread.statusIds empty (no direction rule)');
  need(s.delivery.sent.length + s.delivery.delivered.length + s.delivery.read.length > 0, 'no server-reached delivery literal (D13-WA-TICKS-READABLE)');
  need(s.notOnWhatsAppTexts.length > 0, 'notOnWhatsAppTexts empty');
  need(s.notifications.keyField !== 'none', 'notifications.keyField none (D-NOTIF-STABLE-ID-WA)');
  if (s.notifications.numberPattern !== null) {
    let groups = -1;
    try { groups = new RegExp(`${s.notifications.numberPattern}|`).exec('')?.length ?? -1; } catch { groups = -1; }
    need(groups === 2, 'notifications.numberPattern needs exactly one capture group');
  }
  return p;
}
```

`v2/services/phone/src/domain/apps/whatsapp/wa-labels.ts`:

```ts
// v2/services/phone/src/domain/apps/whatsapp/wa-labels.ts — the labels WhatsApp prints: time of a bubble, day
// separators, numbers in titles (spec §7.5 "Zaman, pencereyle eşleşir … tarih ayraçları ayrıştırılarak"). The device
// language is English (spec §7.5, §12.3); "today"/"yesterday" come from the recorded spec. Pure.

/** Bidi and invisible marks Android wraps around numbers and times. */
const MARKS_RE = /[‎‏‪-‮⁦-⁩]/gu;
const SPACES_RE = /[\s  ]+/gu;
export const cleanLabel = (s: string): string => s.replace(MARKS_RE, '').replace(SPACES_RE, ' ').trim();

/** "10:45", "9:05 PM", "9:05 p.m." → "HH:MM" (24 h); null when the label is not a clock time. */
export function parseTimeLabel(label: string): string | null {
  const m = /^(\d{1,2}):(\d{2})(?: ?([ap])\.?m\.?)?$/i.exec(cleanLabel(label));
  if (!m) return null;
  let h = Number(m[1]);
  const min = Number(m[2]);
  const ampm = m[3]?.toLowerCase();
  if (min > 59 || h > 23) return null;
  if (ampm !== undefined) {
    if (h < 1 || h > 12) return null;
    if (ampm === 'a' && h === 12) h = 0;
    if (ampm === 'p' && h !== 12) h += 12;
  }
  return `${String(h).padStart(2, '0')}:${String(min).padStart(2, '0')}`;
}

const MONTHS = ['january', 'february', 'march', 'april', 'may', 'june', 'july', 'august', 'september', 'october', 'november', 'december'];
const WEEKDAYS = ['sunday', 'monday', 'tuesday', 'wednesday', 'thursday', 'friday', 'saturday'];
const monthOf = (word: string): number | null => {
  const w = word.toLowerCase().replace(/\.$/, '');
  const i = MONTHS.findIndex((m) => m === w || (w.length >= 3 && m.startsWith(w)));
  return i < 0 ? null : i + 1;
};

function isoOf(y: number, m: number, d: number): string | null {
  const t = Date.UTC(y, m - 1, d);
  const dt = new Date(t);
  if (dt.getUTCFullYear() !== y || dt.getUTCMonth() !== m - 1 || dt.getUTCDate() !== d) return null;
  return dt.toISOString().slice(0, 10);
}
function shiftDays(day: string, delta: number): string {
  const [y, m, d] = day.split('-').map(Number) as [number, number, number];
  return new Date(Date.UTC(y, m - 1, d + delta)).toISOString().slice(0, 10);
}
const weekdayOf = (day: string): number => {
  const [y, m, d] = day.split('-').map(Number) as [number, number, number];
  return new Date(Date.UTC(y, m - 1, d)).getUTCDay();
};

/**
 * A day separator → 'YYYY-MM-DD' in the device's time zone, relative to `today` (the device-local date of the read).
 * Recognised: the recorded today / yesterday words; a weekday name (the most recent such day before yesterday, within
 * a week); "September 24, 2026", "24 September 2026", "September 24" (this year, or last year when that is still in
 * the future); and numeric dates in the recorded order. Anything else is null — the matcher then has no day.
 */
export function resolveDayLabel(label: string, dates: { today: readonly string[]; yesterday: readonly string[]; numericOrder: 'MDY' | 'DMY' | null }, today: string | null): string | null {
  const l = cleanLabel(label);
  const lower = l.toLowerCase();
  if (today !== null && dates.today.some((t) => t.toLowerCase() === lower)) return today;
  if (today !== null && dates.yesterday.some((t) => t.toLowerCase() === lower)) return shiftDays(today, -1);
  const wd = WEEKDAYS.indexOf(lower);
  if (wd >= 0 && today !== null) {
    for (let back = 2; back <= 7; back++) {
      const d = shiftDays(today, -back);
      if (weekdayOf(d) === wd) return d;
    }
    return null;
  }
  let m = /^([A-Za-z]+\.?) (\d{1,2}),? (\d{4})$/.exec(l);
  if (m) { const mo = monthOf(m[1] ?? ''); return mo === null ? null : isoOf(Number(m[3]), mo, Number(m[2])); }
  m = /^(\d{1,2}) ([A-Za-z]+\.?),? (\d{4})$/.exec(l);
  if (m) { const mo = monthOf(m[2] ?? ''); return mo === null ? null : isoOf(Number(m[3]), mo, Number(m[1])); }
  m = /^([A-Za-z]+\.?) (\d{1,2})$/.exec(l);
  if (m && today !== null) {
    const mo = monthOf(m[1] ?? '');
    if (mo === null) return null;
    const y = Number(today.slice(0, 4));
    const thisYear = isoOf(y, mo, Number(m[2]));
    return thisYear !== null && thisYear > today ? isoOf(y - 1, mo, Number(m[2])) : thisYear;
  }
  m = /^(\d{1,2})[/.](\d{1,2})[/.](\d{2}|\d{4})$/.exec(l);
  if (m && dates.numericOrder !== null) {
    const a = Number(m[1]);
    const b = Number(m[2]);
    const yRaw = Number(m[3]);
    const y = (m[3] ?? '').length === 2 ? 2000 + yRaw : yRaw;
    return dates.numericOrder === 'MDY' ? isoOf(y, a, b) : isoOf(y, b, a);
  }
  return null;
}

/** A title or label that is only a phone number ("+90 500 000 00 02", bidi-wrapped) → E.164; else null. A display
 *  name is never an identity (spec §7.5); a number shown as the title is what WhatsApp shows for an unsaved contact. */
export function phoneFromLabel(label: string | null): string | null {
  if (label === null) return null;
  const l = cleanLabel(label);
  if (!/^\+[\d ().-]{7,24}$/.test(l)) return null;
  const digits = l.replace(/\D/g, '');
  return digits.length >= 8 && digits.length <= 15 ? `+${digits}` : null;
}

/** The E.164 number's digits for a wa.me link ("+905000000002" → "905000000002"). */
export const waDigits = (e164: string): string => e164.replace(/\D/g, '');

/** Spec §7.5 "Gönderim": https://wa.me/<number>?text=<text> (the text arrives through the intent, no keyboard). */
export function waMeUrl(e164: string, text: string | null): string {
  return text === null ? `https://wa.me/${waDigits(e164)}` : `https://wa.me/${waDigits(e164)}?text=${encodeURIComponent(text)}`;
}
```

- [ ] **Step 4: Run it and see it pass**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/domain/apps/whatsapp && pnpm exec tsc -b services/phone`
Expected: `Tests: 4 passed, 4 total`; `tsc -b` prints nothing.

- [ ] **Step 5: Commit**

Run from the repository root:

```bash
git add v2/services/phone/src/domain/apps/whatsapp \
  && git commit -m "feat(v2-phone): the WhatsApp driver's data shape, its usability check and its label parsing"
```

### Task 4: The WhatsApp recording session on plan 12's toolkit — the catalogue, the manifest and `recordWhatsApp`

**Files:**
- Create: `v2/experiments/phone/src/rec/catalogue-wa.ts`, `v2/experiments/phone/src/rec/manifest-wa.ts`, `v2/experiments/phone/src/rec/record-whatsapp.ts`
- Test: `v2/experiments/phone/src/rec/record-whatsapp.spec.ts`

**Interfaces:**
- Consumes: Task 2 — `findPhones`, `ReservedPhoneMap`, `reservedE164`, `policyFor(ids, approved, numbers)`; plan 12 Task 11 — `Aliases`, `conversationIdsOf`, `notificationLabelCandidates`, `recordPackageOf`, `replaceIdentities`, `sanitiseNotificationRecords`, `sanitiseUiXml`, `splitNotificationRecords`, `uiLabelCandidates`, `type RawNotificationRecord`; plan 12 Task 12 — `interface RecDevice { pageSource(); rawDump(); typeIntoFocused(text); notificationDump(); openLink(url, pkg); sleep(ms) }`, `interface RecOutput { raw(name, content); fixture(name, content) }` (`rec/record-instagram.ts`), `recNodes(xml)` (`rec/rec-nodes.ts`), `tokenOf(runId, n)` (`rec/catalogue.ts`); plan 05 — `type Operator` (`lib/prompt.ts`).
- Produces: `type WaRole`, `type WaPackageName`, `type WaTokenLabel`, `interface WaCaptureStep`, `interface WaNotificationStep`, `type WaStep`, `waBusinessSteps(): WaStep[]`, `waProbeSteps(): WaStep[]`, `waStepsFor(role)`, `waTokenNumbers(steps): Map<WaTokenLabel, number>`, `WA_NEVER_RECORDED` (`rec/catalogue-wa.ts`); `interface WaRecordingManifest` (`rec/manifest-wa.ts`, the writer's side of contracts §6.5(b)); `interface WaRecordOptions`, `UNASSIGNED_NUMBER`, `numbersLeakChecked(text, numbers, file): string`, `recordWhatsApp(dev: RecDevice, op: Operator, out: RecOutput, o: WaRecordOptions): Promise<WaRecordingManifest>` (`rec/record-whatsapp.ts`).

Contracts §6.5(i) "Recording sessions" and §6.5(b), D323; spec §7.5 (one UiAutomation client), §10.6, §14
"Sıralama notları". The session is plan 12's, walked over WhatsApp's catalogue: the operator does every tap; the
recorder opens `wa.me` links (`-p <package>`), types the run's tokens `JRC-<run id>-<nn>` into the field the operator
focused (in this app for an outbound message, in the peer app for an inbound one), and reads Appium's page source and
`uiautomator dump` of each screen and `dumpsys notification --noredact p com.whatsapp` for each notification case. A
notification case is the changed record of this app that holds the step's last token, or — for a case the peer acts on
afterwards (delete, edit, react) or that carries no token (a voice note, a missed call) — the record of a conversation
seen before, or any changed record of the app. What the phone does not produce is listed under `unrecorded` with its
reason, never invented; the five screens no session may provoke (`WA_NEVER_RECORDED`: the login screen, the
restriction screen, the logged-out notice, the update prompt, "app not responding") are always listed (spec B2: a
WhatsApp logout is detected by the probe only). After the walk every text segment that sanitising would mask is
offered once — numbers already reserved — and the operator approves only the app's own wording; the fixtures are then
written sanitised, each checked that neither real number survives in any shape (`numbersLeakChecked`), with
`manifest.json`: plan 12's header (schema … runId, approvedLabels) and the `WaManifest` part (the run's tokens by step
label, the reserved identities, screens, notifications, unrecorded) whose `roles`, `literals`, `notification` and
`numericDateOrder` stay null for the executor to fill in Task 14.

- [ ] **Step 1: Write the failing test**

`v2/experiments/phone/src/rec/record-whatsapp.spec.ts` (a scripted fake phone and operator; every value invented or
assembled at run time):

```ts
// v2/experiments/phone/src/rec/record-whatsapp.spec.ts — the WhatsApp recording session (plan 13) against a scripted
// fake phone and a scripted operator. The two "real" numbers are assembled at run time from the unassigned prefix 500
// outside the reserved block (plan 01c rule 13); the test proves neither reaches a fixture in any shape, that every
// required step lands in the manifest and that what was not recorded is listed with its reason.
import type { Operator } from '../lib/prompt';
import { waBusinessSteps, waTokenNumbers, WA_NEVER_RECORDED } from './catalogue-wa';
import { numbersLeakChecked, recordWhatsApp } from './record-whatsapp';
import type { RecDevice } from './record-instagram';

const PKG = 'com.whatsapp.w4b';
const SELF = ['+90', '500', '123', '45', '01'].join(' ');
const PEER = ['+90', '500', '123', '45', '02'].join(' ');
const SELF_DIGITS = SELF.replace(/\D/g, '');
const PEER_DIGITS = PEER.replace(/\D/g, '');
const RUN = '0a1b2c3d';
const DOMAIN = ['s', 'example', 'invalid'].join('.');
const id = (n: string): string => `${PKG}:id/syn_${n}`;

class FakeWhatsApp implements RecDevice {
  screen: 'home' | 'chat' | 'not-on-wa' = 'home';
  compose = '';
  focus: 'own' | 'peer' | 'edit' = 'own';
  peerDraft = '';
  messages: Array<{ dir: 'in' | 'out'; text: string }> = [];
  records: string[] = [];

  private node(cls: string, attrs: Record<string, string>): string {
    return `<${cls}${Object.entries({ package: PKG, class: cls, ...attrs }).map(([k, v]) => ` ${k}="${v}"`).join('')} />`;
  }
  async pageSource(): Promise<string> {
    const n = (cls: string, a: Record<string, string>): string => this.node(cls, a);
    let body = n('android.widget.TextView', { 'resource-id': id('chats_tab'), text: 'Chats', bounds: '[0,0][540,100]' });
    if (this.screen === 'chat') {
      body = n('android.widget.TextView', { 'resource-id': id('title'), text: PEER, bounds: '[100,80][800,160]' })
        + this.messages.map((m, i) => n('android.widget.TextView', { 'resource-id': id(m.dir === 'in' ? 'in_text' : 'out_text'), text: m.text, ...(m.dir === 'out' ? { 'content-desc': 'Delivered' } : {}), bounds: `[0,${200 + i * 60}][900,${250 + i * 60}]` })).join('')
        + n('android.widget.EditText', { 'resource-id': id('compose'), text: this.compose === '' ? 'Message' : this.compose, focused: 'true', bounds: '[0,2200][900,2300]' })
        + n('android.widget.ImageButton', { 'resource-id': id('send'), 'content-desc': 'Send', clickable: 'true', bounds: '[900,2200][1080,2300]' });
    }
    if (this.screen === 'not-on-wa') body = n('android.widget.TextView', { 'resource-id': id('dialog_message'), text: "+90 500 000 00 99 isn't on WhatsApp.", bounds: '[0,900][1080,1000]' });
    return `<?xml version='1.0' encoding='UTF-8' standalone='yes' ?>\n<hierarchy index="0" class="hierarchy" rotation="0" width="1080" height="2400">${body}</hierarchy>`;
  }
  async rawDump(): Promise<string | null> { return (await this.pageSource()).replace(/<android\.widget\.\w+/g, '<node'); }
  async typeIntoFocused(text: string): Promise<boolean> {
    if (this.focus === 'edit') {                                         // the edited message replaces the last inbound one
      const last = [...this.messages].reverse().find((m) => m.dir === 'in');
      if (last !== undefined) { last.text = text; this.post(text); }
    } else if (this.focus === 'peer') this.peerDraft = text;
    else this.compose = text;
    return true;
  }
  async notificationDump(): Promise<string | null> { return ["Current Notification Manager state (filtered to 'com.whatsapp'):", '  Notification List:', ...this.records].join('\n'); }
  async openLink(url: string, pkg: string): Promise<boolean> {
    if (pkg !== PKG) return false;
    const u = new URL(url);
    this.screen = u.pathname.slice(1) === PEER_DIGITS ? 'chat' : 'not-on-wa';
    this.compose = u.searchParams.get('text') ?? '';
    return true;
  }
  async sleep(): Promise<void> { /* the fake is instant */ }

  /** WhatsApp keeps one notification record per conversation and updates it in place (the newest text on top). */
  private post(text: string): void {
    const inbound = this.messages.filter((m) => m.dir === 'in');
    this.records = [
      `    NotificationRecord(0x0abc0001: pkg=${PKG} user=UserHandle{0} id=7 tag=${PEER_DIGITS}@${DOMAIN} importance=4 key=0|${PKG}|7|${PEER_DIGITS}@${DOMAIN}|10123: Notification(channel=msgs shortcut=x contentView=null))`,
      `      shortcut=${PEER_DIGITS}@${DOMAIN} found valid? true`, `      android.title=String (${PEER})`, `      android.text=String (${text})`,
      '      android.isGroupConversation=Boolean (false)',
      ...inbound.map((m, i) => `      [${i}] Bundle[{sender=${PEER}, text=${m.text}, time=17909352000${String(i).padStart(2, '0')}}]`),
    ];
  }
  peerSends(): void { this.messages.push({ dir: 'in', text: this.peerDraft }); this.post(this.peerDraft); this.peerDraft = ''; }
  ownSends(): void { this.messages.push({ dir: 'out', text: this.compose }); this.compose = ''; }
}

const APPROVE = new Set(['Send', 'Message', 'Delivered', 'Chats', "isn't on WhatsApp."]);
function fakeOperator(phone: FakeWhatsApp): Operator & { asked: string[] } {
  const asked: string[] = [];
  return {
    asked,
    say: () => undefined,
    async step(instruction) {
      if (instruction.includes('Open WhatsApp, open its chat') || instruction.includes('caption field')) phone.focus = 'peer';
      if (instruction.includes('choose Edit')) phone.focus = 'edit';
      if (instruction.startsWith('Tap the message field of this chat')) phone.focus = 'own';
      if (instruction.startsWith('Tap Send in WhatsApp now')) phone.peerSends();
      if (instruction.startsWith('Tap Send in WhatsApp Business;')) phone.ownSends();
      if (instruction.startsWith('Go to the home screen') || instruction.startsWith('Save the probe number')) phone.screen = 'home';
      if (instruction.startsWith('Open WhatsApp Business on its chat list') || instruction.startsWith('Open WhatsApp Business\'s Settings')) phone.screen = 'home';
    },
    async ask(q) {
      asked.push(q);
      if (q.startsWith('Optional step')) return 'no';
      const m = /^"(.*)" — \(yes\/no\)$/s.exec(q);
      return m !== null && APPROVE.has(m[1] ?? '') ? 'yes' : 'no';
    },
  };
}

describe('recordWhatsApp (the business app)', () => {
  it('records every required step and writes only sanitised fixtures: reserved numbers, kept tokens, masked texts', async () => {
    const phone = new FakeWhatsApp();
    const op = fakeOperator(phone);
    const raw = new Map<string, string>();
    const fixtures = new Map<string, string>();
    const manifest = await recordWhatsApp(phone, op, { raw: async (n, c) => { raw.set(n, c); }, fixture: async (n, c) => { fixtures.set(n, c); } }, {
      role: 'BUSINESS', packageName: PKG, versionName: '2.26.18.75', self: SELF, counterpart: PEER, runId: RUN, recordedOn: '2026-10-03',
      device: { model: 'Test', androidVersion: '14' }, notificationWindowMs: 3_000,
    });

    expect(Object.keys(manifest.notifications)).toEqual(['one-text', 'two-texts', 'media', 'edited', 'long-text', 'group', 'one-text-saved']);
    expect(manifest.notifications['one-text']).toBe('notif-one-text.txt');
    expect(Object.keys(manifest.screens)).not.toContain('chat-group');
    expect(manifest.screens['chat-draft']).toEqual({ appium: 'chat-draft.appium.xml', uiautomator: 'chat-draft.uiautomator.xml' });
    expect(manifest.unrecorded).toEqual(expect.arrayContaining([
      { step: 'B14 chat-group', reason: 'skipped by the operator' }, { step: 'B21 chat-yesterday', reason: 'skipped by the operator' },
      { step: 'B8 voice', reason: 'no notification record within 3 s' }, ...WA_NEVER_RECORDED,
    ]));
    expect(manifest.tokens).toMatchObject({ DRAFT: `JRC-${RUN}-01`, IN1: `JRC-${RUN}-02` });
    expect(manifest.identities).toEqual({ self: '+905000000001', counterpart: '+905000000002' });
    expect(manifest).toMatchObject({ schema: 1, packageName: PKG, role: 'BUSINESS', userId: 0, roles: null, literals: null, notification: null, numericDateOrder: null });
    expect(manifest.approvedLabels).toEqual(['Chats', 'Delivered', 'Message', 'Send', "isn't on WhatsApp."]);

    const notif = fixtures.get('notif-one-text.txt') ?? '';
    expect(notif).toContain(`tag=905000000002@${DOMAIN}`);
    expect(notif).toContain('android.title=String (+90 500 000 00 02)');
    expect(notif).toContain(`android.text=String (JRC-${RUN}-02)`);
    expect(fixtures.get('chat-numeric.appium.xml')).toContain('text="+90 500 000 00 02"');
    expect(fixtures.get('not-on-whatsapp.appium.xml')).toContain("text=\"+90 500 000 00 99 isn't on WhatsApp.\"");
    expect(fixtures.get('chat-draft.appium.xml')).toContain(`text="JRC-${RUN}-01"`);
    const all = [...fixtures.values()].join('\n');
    expect(all).not.toMatch(new RegExp(`${SELF_DIGITS.slice(2)}|${PEER_DIGITS.slice(2)}|500 123 45`));
    expect([...raw.values()].join('\n')).toContain(PEER_DIGITS);                                // raw captures keep the truth (machine only)
    expect(op.asked.filter((q) => /^"/.test(q)).every((q) => !q.includes('123 45'))).toBe(true);   // no real number shown for approval
  });

  it('numbers the run\'s tokens in catalogue order and refuses a fixture that still holds a real number', () => {
    expect([...waTokenNumbers(waBusinessSteps()).keys()].slice(0, 4)).toEqual(['DRAFT', 'IN1', 'IN2', 'IN3']);
    expect(() => numbersLeakChecked(`title=${PEER}`, [SELF, PEER], 'x.txt')).toThrow(/real number/);
    expect(numbersLeakChecked('title=+90 500 000 00 02', [SELF, PEER], 'x.txt')).toBe('title=+90 500 000 00 02');
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run from `v2/`: `pnpm --filter @jeeta/phone-experiments exec jest --config jest.config.cjs src/rec/record-whatsapp.spec.ts`
Expected: FAIL with `Cannot find module './catalogue-wa' from 'src/rec/record-whatsapp.spec.ts'`.

- [ ] **Step 3: Implement**

`v2/experiments/phone/src/rec/catalogue-wa.ts`:

```ts
// v2/experiments/phone/src/rec/catalogue-wa.ts — what one recording session of a WhatsApp app captures, in order
// (plan 13; spec §7.5 "Sürücüler": selectors are derived from recorded, sanitised dumps of the validated version;
// contracts §6.5(i) "Recording sessions", D323). Pure data: record-whatsapp.ts walks it. Every message the session
// sends is one of the run's tokens (JRC-<run id>-<nn>), typed by the recorder into the field the operator focused; the
// operator does every tap. Precondition (runbook whatsapp.md §3): the day before, the probe app wrote one message to the
// business number (so a YESTERDAY separator exists), and the probe number is not saved as a contact on the phone.

export type WaRole = 'BUSINESS' | 'PROBE';
export type WaPackageName = 'com.whatsapp.w4b' | 'com.whatsapp';
/** The labels of the run's tokens: each becomes JRC-<run id>-<nn>, numbered in catalogue order. LONG is typed with a
 *  160-word tail (the truncation case). */
export type WaTokenLabel = 'DRAFT' | 'IN1' | 'IN2' | 'IN3' | 'IN4' | 'OUT0' | 'OUT1' | 'OUT2' | 'CAP' | 'DEL' | 'EDIT1' | 'EDIT2' | 'LONG' | 'GRP' | 'CONFIRM';

export interface WaCaptureStep {
  kind: 'capture';
  /** The script's step id (B1 … B21, P1 … P8) — what `unrecorded` names. */
  id: string;
  /** The capture's file stem: <name>.appium.xml, <name>.uiautomator.xml. */
  name: string;
  optional: boolean;
  /** Shown before anything happens; `{peerApp}` / `{thisApp}` name the two apps. */
  instruction: string;
  /** The recorder opens https://wa.me/<number>[?text=<token>] with -p <this app> before the capture. */
  open: { to: 'counterpart' | 'unassigned'; text: WaTokenLabel | null } | null;
  /** The recorder types this token into the field the operator focused in THIS app (an outbound message). */
  typeToken: WaTokenLabel | null;
  /** Shown after the open / the typing, right before the capture (tap Send, wait for a tick, scroll …). */
  ready: string | null;
  /** Tokens that must be visible on the capture. */
  shows: readonly WaTokenLabel[];
  /** Shown after the capture (delete a draft, go back, unmute …). */
  after: string | null;
}

export interface WaNotificationStep {
  kind: 'notification';
  id: string;
  /** The case name: the fixture is notif-<name>.txt. */
  name: string;
  /** false: no record within the window is listed under `unrecorded` (the experiment may have recorded no-record). */
  required: boolean;
  instruction: string;
  /** Typed one by one into the PEER app's focused field; the operator taps Send after each. */
  tokens: readonly WaTokenLabel[];
  /** An action after the messages were sent (delete, edit, react); the dump is then taken of what changed after it. */
  then: string | null;
  /** A token typed into the field focused during `then` (the edited text). */
  thenToken: WaTokenLabel | null;
  /** Which changed records are the case's: the one holding the last token, any of a conversation seen before, or any of
   *  this app (a missed call). */
  match: 'token' | 'conversation' | 'package';
}

export type WaStep = WaCaptureStep | WaNotificationStep;

const cap = (s: Pick<WaCaptureStep, 'id' | 'name' | 'instruction'> & Partial<WaCaptureStep>): WaCaptureStep => ({
  kind: 'capture', optional: false, open: null, typeToken: null, ready: null, shows: [], after: null, ...s,
});
const notif = (s: Pick<WaNotificationStep, 'id' | 'name' | 'instruction'> & Partial<WaNotificationStep>): WaNotificationStep => ({
  kind: 'notification', required: false, tokens: [], then: null, thenToken: null, match: 'token', ...s,
});
const CHAT = { to: 'counterpart' as const, text: null };
const SEND_CONFIRM = { to: 'counterpart' as const, text: 'CONFIRM' as const };
const PEER_SENDS = 'Go to the home screen. Open {peerApp}, open its chat with {thisApp}\'s number and tap its message field; press Enter here: the recorder types the token, then tap Send in {peerApp} yourself.';
const SEND_AND_WAIT = 'Tap Send in {thisApp} and wait as the step says, then press Enter.';

/** WhatsApp Business (the business account) recorded with the probe app as its peer. */
export function waBusinessSteps(): WaStep[] {
  return [
    cap({ id: 'B1', name: 'chat-numeric', instruction: 'Nothing to do: press Enter. The recorder opens the chat with the probe number by its wa.me link (the header shows the number: the probe is not a saved contact).', open: CHAT }),
    cap({ id: 'B2', name: 'chat-draft', instruction: 'Press Enter: the recorder opens the chat with a wa.me draft. Do NOT tap Send.', open: { to: 'counterpart', text: 'DRAFT' }, shows: ['DRAFT'], after: 'Delete the draft from the message field by hand, then press Enter.' }),
    notif({ id: 'B3', name: 'one-text', required: true, instruction: PEER_SENDS, tokens: ['IN1'] }),
    cap({ id: 'B3', name: 'chat-inbound', instruction: 'Press Enter: the recorder opens the chat with the probe.', open: CHAT, shows: ['IN1'] }),
    notif({ id: 'B4', name: 'two-texts', required: true, instruction: PEER_SENDS, tokens: ['IN2', 'IN3'] }),
    cap({ id: 'B5a', name: 'chat-ticks-sent', instruction: 'In Settings → Apps → WhatsApp ({peerApp}) tap Force stop (a stopped app is not woken by its push). Then press Enter: the recorder opens the chat with the probe.', open: CHAT, typeToken: 'OUT0', ready: 'Tap Send in {thisApp}; wait until the new bubble shows ONE tick; press Enter.', shows: ['OUT0'], after: 'Open {peerApp} on its chat list (not the chat) so the message is delivered; press Enter.' }),
    cap({ id: 'B5', name: 'chat-ticks-delivered', instruction: 'Press Enter: the recorder opens the chat with the probe.', open: CHAT, typeToken: 'OUT1', ready: 'Tap Send in {thisApp}; do NOT open the chat in {peerApp}; wait for the delivered ticks; press Enter.', shows: ['OUT1'] }),
    cap({ id: 'B6', name: 'chat-ticks-read', instruction: 'Open the chat with the business in {peerApp} for five seconds, then press Enter: the recorder opens the chat again.', open: CHAT, ready: 'Wait until the ticks of OUT1 show as read; press Enter.', shows: ['OUT1'] }),
    cap({ id: 'B7', name: 'chat-ticks-pending', instruction: 'Turn airplane mode ON (adb keeps working over USB). Press Enter: the recorder opens the chat with the probe.', open: CHAT, typeToken: 'OUT2', ready: 'Tap Send in {thisApp}; the bubble shows a clock icon; press Enter.', shows: ['OUT2'], after: 'Turn airplane mode OFF; press Enter.' }),
    notif({ id: 'B8', name: 'media', instruction: 'Go to the home screen. In {peerApp}, in the chat with the business, attach a photo of a plain wall; tap the caption field; press Enter here: the recorder types the caption token; tap Send.', tokens: ['CAP'] }),
    notif({ id: 'B8', name: 'voice', instruction: 'Go to the home screen. In {peerApp}, in the same chat, record and send a two-second voice note (say nothing), then press Enter.', match: 'conversation' }),
    cap({ id: 'B8', name: 'chat-media', instruction: 'Press Enter: the recorder opens the chat with the probe.', open: CHAT, shows: ['CAP'] }),
    notif({ id: 'B9', name: 'deleted', instruction: PEER_SENDS, tokens: ['DEL'], then: 'In {peerApp} long-press that message, choose Delete → Delete for everyone; press Enter.', match: 'conversation' }),
    cap({ id: 'B9', name: 'chat-deleted', instruction: 'Press Enter: the recorder opens the chat with the probe.', open: CHAT }),
    notif({ id: 'B10', name: 'edited', instruction: PEER_SENDS, tokens: ['EDIT1'], then: 'In {peerApp} long-press that message, choose Edit; keep the text field focused; press Enter: the recorder replaces the text; then tap the tick to save.', thenToken: 'EDIT2', match: 'conversation' }),
    cap({ id: 'B10', name: 'chat-edited', instruction: 'Press Enter: the recorder opens the chat with the probe.', open: CHAT, shows: ['EDIT2'] }),
    notif({ id: 'B11', name: 'reaction', instruction: 'Go to the home screen. In {peerApp} long-press the business message OUT1 and react with 👍; press Enter.', match: 'conversation' }),
    notif({ id: 'B12', name: 'missed-call', instruction: 'Go to the home screen. From {peerApp} call the business number; do not answer; hang up after 10 seconds; press Enter.', match: 'package' }),
    notif({ id: 'B13', name: 'long-text', required: true, instruction: PEER_SENDS, tokens: ['LONG'] }),
    cap({ id: 'B13', name: 'chat-long', instruction: 'Press Enter: the recorder opens the chat with the probe.', open: CHAT, shows: ['LONG'] }),
    notif({ id: 'B14', name: 'group', instruction: 'Go to the home screen. In {peerApp} create a group named "Xx" with the business number, open it, tap its message field and press Enter here: the recorder types the token; tap Send. Do NOT open the group in {thisApp}.', tokens: ['GRP'] }),
    cap({ id: 'B14', name: 'chat-group', optional: true, instruction: 'Open the group "Xx" in {thisApp}; press Enter.', shows: ['GRP'] }),
    cap({ id: 'B15', name: 'chat-list', instruction: 'Open {thisApp} on its chat list (the Chats tab); press Enter.' }),
    cap({ id: 'B16', name: 'chat-list-muted', instruction: 'In {thisApp} long-press the chat with the probe, Mute → 8 hours; stay on the chat list; press Enter.', after: 'Unmute that chat again; press Enter.' }),
    notif({ id: 'B17', name: 'one-text-saved', required: true, instruction: 'Save the probe number in the phone\'s Contacts as "Prob Hesap". Then: ' + PEER_SENDS, tokens: ['IN4'] }),
    cap({ id: 'B17', name: 'chat-saved', instruction: 'Press Enter: the recorder opens the chat with the probe (the header now shows a name).', open: CHAT, shows: ['IN4'] }),
    cap({ id: 'B18', name: 'contact-info', instruction: 'In that chat tap the header (the contact info opens); press Enter.', after: 'Press BACK; press Enter.' }),
    cap({ id: 'B19', name: 'not-on-whatsapp-lookup', instruction: 'Press Enter: the recorder opens a chat with the unassigned number +90 500 000 00 99 (WhatsApp looks it up online first).', open: { to: 'unassigned', text: null } }),
    cap({ id: 'B19', name: 'not-on-whatsapp', instruction: 'Wait until the "… isn\'t on WhatsApp" message shows; press Enter.', after: 'Press BACK; press Enter.' }),
    cap({ id: 'B20', name: 'settings', instruction: 'Open {thisApp}\'s Settings; press Enter.' }),
    cap({ id: 'B20', name: 'linked-devices', instruction: 'Open "Linked devices"; press Enter. Change nothing.', after: 'Press BACK twice; press Enter.' }),
    cap({ id: 'B21', name: 'chat-yesterday', optional: true, instruction: 'Press Enter: the recorder opens the chat with the probe.', open: CHAT, ready: 'Scroll up until the day separator above today\'s messages (YESTERDAY, from the message the probe sent the day before) shows; press Enter.' }),
    cap({ id: 'B22', name: 'send-confirm', optional: true, instruction: 'ONLY when the gate printed BRANCH D-WA-SEND-ONE-TAP no (plan 13 Task 18). Press Enter: the recorder opens the chat with a wa.me draft.', open: SEND_CONFIRM, ready: 'Tap Send in {thisApp} by hand; while the confirmation shows, press Enter.', after: 'Confirm the send by hand; press Enter.' }),
  ];
}

/** WhatsApp (the probe account) recorded with WhatsApp Business as its peer. */
export function waProbeSteps(): WaStep[] {
  return [
    cap({ id: 'P1', name: 'chat-numeric', instruction: 'Nothing to do: press Enter. The recorder opens the chat with the business number by its wa.me link.', open: CHAT }),
    cap({ id: 'P2', name: 'chat-draft', instruction: 'Press Enter: the recorder opens the chat with a wa.me draft. Do NOT tap Send.', open: { to: 'counterpart', text: 'DRAFT' }, shows: ['DRAFT'], after: 'Delete the draft from the message field by hand, then press Enter.' }),
    notif({ id: 'P3', name: 'one-text', required: true, instruction: PEER_SENDS, tokens: ['IN1'] }),
    cap({ id: 'P3', name: 'chat-inbound', instruction: 'Press Enter: the recorder opens the chat with the business.', open: CHAT, shows: ['IN1'] }),
    cap({ id: 'P4', name: 'chat-ticks-delivered', instruction: 'Press Enter: the recorder opens the chat with the business.', open: CHAT, typeToken: 'OUT1', ready: 'Tap Send in {thisApp}; do NOT open the chat in {peerApp}; wait for the delivered ticks; press Enter.', shows: ['OUT1'] }),
    cap({ id: 'P4', name: 'chat-ticks-read', instruction: 'Open the chat with the probe in {peerApp} for five seconds, then press Enter: the recorder opens the chat again.', open: CHAT, ready: 'Wait until the ticks of OUT1 show as read; press Enter.', shows: ['OUT1'] }),
    cap({ id: 'P5', name: 'chat-list', instruction: 'Open {thisApp} on its chat list (the Chats tab); press Enter.' }),
    cap({ id: 'P6', name: 'contact-info', instruction: 'Press Enter: the recorder opens the chat with the business.', open: CHAT, ready: 'Tap the chat header (the contact info opens); press Enter.', after: 'Press BACK; press Enter.' }),
    cap({ id: 'P7', name: 'not-on-whatsapp-lookup', instruction: 'Press Enter: the recorder opens a chat with the unassigned number +90 500 000 00 99.', open: { to: 'unassigned', text: null } }),
    cap({ id: 'P7', name: 'not-on-whatsapp', instruction: 'Wait until the "… isn\'t on WhatsApp" message shows; press Enter.', after: 'Press BACK; press Enter.' }),
    cap({ id: 'P8', name: 'settings', instruction: 'Open {thisApp}\'s Settings; press Enter.', after: 'Press BACK; press Enter.' }),
    cap({ id: 'P9', name: 'send-confirm', optional: true, instruction: 'ONLY when the gate printed BRANCH D-WA-SEND-ONE-TAP no (plan 13 Task 18). Press Enter: the recorder opens the chat with a wa.me draft.', open: SEND_CONFIRM, ready: 'Tap Send in {thisApp} by hand; while the confirmation shows, press Enter.', after: 'Confirm the send by hand; press Enter.' }),
  ];
}

export const waStepsFor = (role: WaRole): WaStep[] => (role === 'BUSINESS' ? waBusinessSteps() : waProbeSteps());

/** The run's token labels in catalogue order: label → its number n of JRC-<run id>-<nn>. */
export function waTokenNumbers(steps: readonly WaStep[]): Map<WaTokenLabel, number> {
  const out = new Map<WaTokenLabel, number>();
  const add = (l: WaTokenLabel | null): void => { if (l !== null && !out.has(l)) out.set(l, out.size + 1); };
  for (const s of steps) {
    if (s.kind === 'capture') { add(s.open?.text ?? null); add(s.typeToken); for (const l of s.shows) add(l); }
    else { for (const l of s.tokens) add(l); add(s.thenToken); }
  }
  return out;
}

/** Screens no session may provoke (it would put the account at risk; spec B2, §7.5): always listed under `unrecorded`. */
export const WA_NEVER_RECORDED: ReadonlyArray<{ step: string; reason: string }> = [
  { step: 'login screen', reason: 'not provoked: logging the account out risks it (spec B2: WhatsApp logout is detected by the probe only)' },
  { step: 'restriction screen', reason: 'not provokable; WA_DOCUMENTED_RESTRICTION_TEXTS apply (D331)' },
  { step: 'logged-out notice', reason: 'not provoked: logging the account out risks it' },
  { step: 'update prompt', reason: 'auto-update is off; not provokable on demand' },
  { step: 'app not responding dialog', reason: 'not provokable on demand' },
];
```

`v2/experiments/phone/src/rec/manifest-wa.ts`:

```ts
// v2/experiments/phone/src/rec/manifest-wa.ts — manifest.json of a WhatsApp recording (plan 13; contracts §6.5(b),
// D323): plan 12's header fields (schema … runId, approvedLabels) with a WhatsApp package, then plan 13's WaManifest
// part. Parsed strictly by v2/services/phone/test/recorded/whatsapp/wa-manifest.ts — the two must stay field-for-field
// equal. The recorder writes `roles`, `literals`, `notification` and `numericDateOrder` as null: the executor fills them
// in from the sanitised files (plan 13 Task 14); they only point at recorded nodes, never hold an id of their own.
import type { WaPackageName, WaRole, WaTokenLabel } from './catalogue-wa';

export interface WaRecordingManifest {
  schema: 1;
  packageName: WaPackageName;
  versionName: string;
  role: WaRole;
  userId: 0;
  recordedOn: string;
  device: { model: string; androidVersion: string };
  runId: string;
  /** Every text segment the operator approved as the app's own wording (kept verbatim in the fixtures). */
  approvedLabels: string[];
  /** Step label → the token typed in that step (JRC-<run id>-<nn>). */
  tokens: Partial<Record<WaTokenLabel, string>>;
  /** The run's two accounts as the fixtures show them: reserved slot 01 (this app) and 02 (its counterpart). */
  identities: { self: string; counterpart: string };
  screens: Record<string, { appium: string; uiautomator: string }>;
  /** Case → notif-<case>.txt. */
  notifications: Record<string, string>;
  unrecorded: Array<{ step: string; reason: string }>;
  roles: null;
  literals: null;
  notification: null;
  numericDateOrder: null;
}
```

`v2/experiments/phone/src/rec/record-whatsapp.ts`:

```ts
// v2/experiments/phone/src/rec/record-whatsapp.ts — one recording session of a WhatsApp app on the owner's phone (plan
// 13; runbook v2/docs/runbooks/whatsapp.md §3; contracts §6.5(i), D323), on plan 12's toolkit: the same RecDevice and
// RecOutput, the same deny-by-default sanitiser — with WhatsApp's number rule (phones.ts) — and the same tokens
// JRC-<run id>-<nn>. The operator does every tap; the recorder only opens wa.me links, types tokens into a focused
// field and reads page sources and notification dumps. Raw captures stay in the run directory (0700/0600); fixtures are
// written only sanitised, after the operator approved the app's own wording (shown with numbers already reserved).
import type { Operator } from '../lib/prompt';
import { tokenOf } from './catalogue';
import {
  WA_NEVER_RECORDED, waStepsFor, waTokenNumbers, type WaCaptureStep, type WaNotificationStep, type WaPackageName, type WaRole,
  type WaTokenLabel,
} from './catalogue-wa';
import type { WaRecordingManifest } from './manifest-wa';
import { findPhones, ReservedPhoneMap, reservedE164 } from './phones';
import { recNodes } from './rec-nodes';
import type { RecDevice, RecOutput } from './record-instagram';
import {
  Aliases, conversationIdsOf, notificationLabelCandidates, policyFor, recordPackageOf, replaceIdentities, sanitiseNotificationRecords,
  sanitiseUiXml, splitNotificationRecords, uiLabelCandidates, type RawNotificationRecord,
} from './sanitise-fixture';

export interface WaRecordOptions {
  role: WaRole;
  packageName: WaPackageName;
  versionName: string;
  /** This app's own number and its counterpart's (E.164), typed for this run only; never written to a fixture. */
  self: string;
  counterpart: string;
  runId: string;
  recordedOn: string;
  device: { model: string; androidVersion: string };
  /** How long a notification step waits for its record (default 60 s). */
  notificationWindowMs?: number;
}

/** A number no WhatsApp account has (the reserved test range, D249): opens WhatsApp's "not on WhatsApp" message. */
export const UNASSIGNED_NUMBER = reservedE164(99);
/** The words after the token of the LONG message (cut on screen: "Read more"; 1,024-character notification text). */
const LONG_TAIL = Array.from({ length: 160 }, () => 'deneme').join(' ');
const APP_NAME: Readonly<Record<WaPackageName, string>> = { 'com.whatsapp.w4b': 'WhatsApp Business', 'com.whatsapp': 'WhatsApp' };
const NO_IDS = { selfUsername: '', selfName: '', peerUsername: '', peerName: '' };

const waMe = (e164: string, text: string | null): string =>
  `https://wa.me/${e164.replace(/\D/g, '')}${text === null ? '' : `?text=${encodeURIComponent(text)}`}`;

interface RawCapture { step: WaCaptureStep; appium: string; uiautomator: string }
interface RawNotification { step: WaNotificationStep; records: RawNotificationRecord[] }

async function askYes(op: Operator, q: string): Promise<boolean> {
  return (await op.ask(`${q} (yes/no)`)).toLowerCase().startsWith('y');
}

/** Last line of defence: neither real number of the run survives in a fixture, in any shape. */
export function numbersLeakChecked(text: string, numbers: readonly string[], file: string): string {
  const tails = numbers.map((n) => n.replace(/\D/g, '').slice(-10));
  const digitsOf = (s: string): string => s.replace(/\D/g, '');
  if (findPhones(text).some((s) => tails.some((t) => digitsOf(s.match).endsWith(t))) || tails.some((t) => text.includes(t))) {
    throw new Error(`${file}: a real number of the run survived sanitising; nothing was written after it`);
  }
  return text;
}

/** Walks the WhatsApp catalogue, has the operator approve the app's wording, writes the sanitised fixtures and the
 *  manifest (header + WaManifest part; roles/literals/notification left null for plan 13 Task 14). */
export async function recordWhatsApp(dev: RecDevice, op: Operator, out: RecOutput, o: WaRecordOptions): Promise<WaRecordingManifest> {
  if (o.self.replace(/\D/g, '') === o.counterpart.replace(/\D/g, '')) throw new Error('the two numbers of a recording must differ');
  const steps = waStepsFor(o.role);
  const numbers = waTokenNumbers(steps);
  const token = (l: WaTokenLabel): string => tokenOf(o.runId, numbers.get(l) ?? 0);
  const typed = (l: WaTokenLabel): string => (l === 'LONG' ? `${token(l)} ${LONG_TAIL}` : token(l));
  const peerApp = APP_NAME[o.packageName === 'com.whatsapp.w4b' ? 'com.whatsapp' : 'com.whatsapp.w4b'];
  const fill = (s: string): string => s.replace(/\{peerApp\}/g, peerApp).replace(/\{thisApp\}/g, APP_NAME[o.packageName]);
  const captures: RawCapture[] = [];
  const notes: RawNotification[] = [];
  const unrecorded: Array<{ step: string; reason: string }> = [];
  const conversationIds = new Set<string>();

  const snapshot = async (): Promise<Map<string, string>> => {
    const m = new Map<string, string>();
    for (const r of splitNotificationRecords((await dev.notificationDump()) ?? '')) if (recordPackageOf(r) === o.packageName) m.set(r.header, r.body.join('\n'));
    return m;
  };
  const typeInto = async (text: string, where: string): Promise<void> => {
    while (!(await dev.typeIntoFocused(text))) await op.step(`No text field is focused: tap the message field in ${where}, then press Enter.`);
  };

  async function capture(step: WaCaptureStep): Promise<RawCapture> {
    for (let attempt = 1; ; attempt++) {
      await op.step(fill(step.instruction));
      if (step.open !== null) {
        const to = step.open.to === 'counterpart' ? o.counterpart : UNASSIGNED_NUMBER;
        if (!(await dev.openLink(waMe(to, step.open.text === null ? null : token(step.open.text)), o.packageName))) { op.say('The link did not open; try again.'); continue; }
      }
      if (step.typeToken !== null) {
        await op.step(`Tap the message field of this chat in ${APP_NAME[o.packageName]}, then press Enter: the recorder types the token.`);
        await typeInto(token(step.typeToken), APP_NAME[o.packageName]);
      }
      if (step.ready !== null) await op.step(fill(step.ready));
      await dev.sleep(1_500);
      const appium = await dev.pageSource();
      const uiautomator = await dev.rawDump();
      const nodes = recNodes(appium);
      const missing = step.shows.map(token).filter((t) => !nodes.some((n) => n.text.includes(t) || n.contentDesc.includes(t)));
      const ownApp = nodes.some((n) => n.packageName === o.packageName);
      if (uiautomator === null || !ownApp || missing.length > 0) {
        op.say(`Capture refused: ${uiautomator === null ? 'the uiautomator dump failed' : !ownApp ? `${o.packageName} is not on screen` : `not visible: ${missing.join(', ')}`}.`);
        if (attempt >= 3) throw new Error(`step ${step.id} ${step.name}: three captures refused; start the session again`);
        continue;
      }
      await out.raw(`${step.name}.appium.xml`, appium);
      await out.raw(`${step.name}.uiautomator.xml`, uiautomator);
      if (step.after !== null) await op.step(fill(step.after));
      return { step, appium, uiautomator };
    }
  }

  async function notification(step: WaNotificationStep): Promise<RawNotification | null> {
    let before = await snapshot();
    await op.step(fill(step.instruction));
    for (const l of step.tokens) {
      await typeInto(typed(l), peerApp);
      await op.step(`Tap Send in ${peerApp} now, then press Enter.`);
    }
    if (step.then !== null) {
      await dev.sleep(3_000);
      before = await snapshot();                                        // the case is what changes after `then`
      await op.step(fill(step.then));
      if (step.thenToken !== null) {
        await typeInto(token(step.thenToken), peerApp);
        await op.step(`Save the edit in ${peerApp} now, then press Enter.`);
      }
    }
    const last = step.tokens.length > 0 ? token(step.tokens[step.tokens.length - 1] as WaTokenLabel) : null;
    const window = o.notificationWindowMs ?? 60_000;
    for (let waited = 0; waited <= window; waited += 1_000) {
      const dump = await dev.notificationDump();
      if (dump !== null) {
        const changed = splitNotificationRecords(dump).filter((r) => recordPackageOf(r) === o.packageName && before.get(r.header) !== r.body.join('\n'));
        const mine = changed.filter((r) => (step.match === 'package' ? true
          : step.match === 'token' && last !== null ? r.body.some((l) => l.includes(last))
            : conversationIdsOf(r).some((id) => conversationIds.has(id))));
        if (mine.length > 0) {
          await out.raw(`notif-${step.name}.dump.txt`, dump);
          for (const r of mine) for (const id of conversationIdsOf(r)) conversationIds.add(id);
          return { step, records: mine };
        }
      }
      await dev.sleep(1_000);
    }
    op.say(`No notification record of ${o.packageName} for ${step.name} within ${Math.round(window / 1000)} s.`);
    return null;
  }

  for (const step of steps) {
    if (step.kind === 'capture') {
      if (step.optional && !(await askYes(op, `Optional step ${step.id} "${step.name}": ${fill(step.instruction)} Do it now?`))) {
        unrecorded.push({ step: `${step.id} ${step.name}`, reason: 'skipped by the operator' });
        continue;
      }
      captures.push(await capture(step));
    } else {
      const n = await notification(step);
      if (n !== null) notes.push(n);
      else if (step.required) throw new Error(`no notification record for ${step.id} ${step.name}: keep ${APP_NAME[o.packageName]} in the background and check D-NOTIF-STABLE-ID-WA`);
      else unrecorded.push({ step: `${step.id} ${step.name}`, reason: `no notification record within ${Math.round((o.notificationWindowMs ?? 60_000) / 1000)} s` });
    }
  }

  // Numbers become reserved before anything is shown: slot 01 = this app's account, 02 = its counterpart, 99 = the
  // unassigned number, others 10, 11, … — the operator never sees a real number among the candidates.
  const reserved = new ReservedPhoneMap([{ number: o.self, slot: 1 }, { number: o.counterpart, slot: 2 }, { number: UNASSIGNED_NUMBER, slot: 99 }]);
  const approved = new Set<string>();
  const probe = policyFor(NO_IDS, approved, reserved);
  const candidates = new Set<string>([
    ...captures.flatMap((c) => [...uiLabelCandidates(c.appium, probe), ...uiLabelCandidates(c.uiautomator, probe)]),
    ...notificationLabelCandidates(notes.flatMap((n) => n.records), probe),
  ]);
  op.say(`\n${candidates.size} texts follow. Answer yes ONLY for the app's own wording that every phone shows (a button, a tab, a\n` +
    'tick description such as "Delivered", "TODAY", "Read more", "isn\'t on WhatsApp.", "Settings"). Answer no for anything a\n' +
    'person wrote or is called: names, messages, captions, "about" lines. When unsure, answer no: a masked text costs nothing.');
  for (const c of candidates) if (await askYes(op, `"${c}" —`)) approved.add(c);
  const policy = policyFor(NO_IDS, approved, reserved);
  const real = [o.self, o.counterpart];

  const aliases = new Aliases();
  const notifications: Record<string, string> = {};
  for (const n of notes) {
    const file = `notif-${n.step.name}.txt`;
    await out.fixture(file, numbersLeakChecked(sanitiseNotificationRecords(n.records, policy, aliases), real, file));
    notifications[n.step.name] = file;
  }
  const screens: Record<string, { appium: string; uiautomator: string }> = {};
  for (const c of captures) {
    const files = { appium: `${c.step.name}.appium.xml`, uiautomator: `${c.step.name}.uiautomator.xml` };
    await out.fixture(files.appium, numbersLeakChecked(sanitiseUiXml(c.appium, policy), real, files.appium));
    await out.fixture(files.uiautomator, numbersLeakChecked(sanitiseUiXml(c.uiautomator, policy), real, files.uiautomator));
    screens[c.step.name] = files;
  }
  const manifest: WaRecordingManifest = {
    schema: 1, packageName: o.packageName, versionName: o.versionName, role: o.role, userId: 0, recordedOn: o.recordedOn,
    device: o.device, runId: o.runId, approvedLabels: [...approved].map((a) => replaceIdentities(a, policy)).sort(),
    tokens: Object.fromEntries([...numbers.keys()].map((l) => [l, token(l)])),
    identities: { self: reservedE164(1), counterpart: reservedE164(2) },
    screens, notifications, unrecorded: [...unrecorded, ...WA_NEVER_RECORDED],
    roles: null, literals: null, notification: null, numericDateOrder: null,
  };
  await out.fixture('manifest.json', numbersLeakChecked(`${JSON.stringify(manifest, null, 2)}\n`, real, 'manifest.json'));
  return manifest;
}
```

- [ ] **Step 4: Run it and see it pass**

Run from `v2/`: `pnpm --filter @jeeta/phone-experiments exec jest --config jest.config.cjs src/rec && pnpm exec tsc -b experiments/phone`
Expected: `record-whatsapp.spec.ts` `2 passed` next to Task 2's and plan 12's suites; exit 0.

- [ ] **Step 5: Commit**

Run from the repository root:

```bash
git add v2/experiments/phone/src/rec/catalogue-wa.ts v2/experiments/phone/src/rec/manifest-wa.ts \
  v2/experiments/phone/src/rec/record-whatsapp.ts v2/experiments/phone/src/rec/record-whatsapp.spec.ts \
  && git commit -m "feat(v2-phone): record both WhatsApp apps on the shared recorder, numbers reserved before any approval"
```

### Task 5: `node dist/run.js rec-wa business|probe` — the owner's command for a WhatsApp recording

**Files:**
- Modify: `v2/experiments/phone/src/rec/record.ts`, `v2/experiments/phone/src/rec/record-instagram.ts` (one doc comment), `v2/experiments/phone/src/run.ts` (all plan 12 Task 12)
- Test: `v2/experiments/phone/src/rec/record.wa.spec.ts`

**Interfaces:**
- Consumes: Task 4 — `recordWhatsApp`, `WaPackageName`, `WaRole`; plan 12 Task 12 — `recIg`, `RecDevice`, `parseRecArgs`, the module-private `need(k)` of `record.ts`; plan 05 — `openSession(env): Promise<Session>`, `type Session` (`lib/appium.ts`), `execOut`, `host`, `sleep`, `type ExpEnv` (`lib/device.ts`), `appVersions`, `deviceInfo` (`lib/info.ts`), `dumpFamily(env, family)` (`lib/notif.ts`), `newRunId`, `runDir(env, experiment, runId)` (`lib/report.ts`), `rawUiDump` (`lib/ui.ts`), `requireRiskAccepted(healthUrl)` (`lib/gate.ts`), the run-time variables `EXP_BUSINESS_WA_DIGITS`, `EXP_PROBE_WA_DIGITS` (plan 05 `lib/channels.ts`).
- Produces: `liveRecDevice(env, session, o: { family: 'com.instagram' | 'com.whatsapp'; userId: number }): RecDevice` (rec-ig now builds its device with it); `interface RecWaArgs { role: WaRole; packageName: WaPackageName }`; `parseRecWaArgs(argv): RecWaArgs`; `recWa(env, op, argv): Promise<void>`; the command `node dist/run.js rec-wa business|probe [--package <pkg>]` (contracts §6.5(i)).

Contracts §6.5(i), D323: the WhatsApp command sits beside `rec-ig` in the experiments package, runs as `jeeta-phone`
after `requireRiskAccepted` (read while the phone service still runs, since it serves the acceptance), then refuses
while `jeeta-phone.service` is active, and keeps raw captures under `/var/lib/jeeta-phone/experiments/rec-wa-<runId>/raw`
(0700/0600, plan 05's `runDir`). Plan 12's live device read the notification dump of `com.instagram` only; it is
parametrised by package family so both commands share it. The two numbers are typed for the run only, as plan 05's
`EXP_BUSINESS_WA_DIGITS` and `EXP_PROBE_WA_DIGITS`, and never written to a file. A `versionName` that cannot be a
`fixturesRef` segment (`[A-Za-z0-9._-]{1,40}`) is refused.

- [ ] **Step 1: Write the failing test**

`v2/experiments/phone/src/rec/record.wa.spec.ts`:

```ts
// v2/experiments/phone/src/rec/record.wa.spec.ts — the `rec-wa` arguments (plan 13 Task 5; contracts §6.5(i)).
import { parseRecWaArgs } from './record';

describe('rec-wa arguments', () => {
  it('business records WhatsApp Business, probe records WhatsApp; --package picks the other WhatsApp app', () => {
    expect(parseRecWaArgs(['business'])).toEqual({ role: 'BUSINESS', packageName: 'com.whatsapp.w4b' });
    expect(parseRecWaArgs(['probe'])).toEqual({ role: 'PROBE', packageName: 'com.whatsapp' });
    expect(parseRecWaArgs(['probe', '--package', 'com.whatsapp.w4b'])).toEqual({ role: 'PROBE', packageName: 'com.whatsapp.w4b' });
  });

  it('refuses anything else, naming the usage', () => {
    expect(() => parseRecWaArgs([])).toThrow('usage: run.js rec-wa business|probe [--package <pkg>]');
    expect(() => parseRecWaArgs(['business', '--package', 'com.instagram.android'])).toThrow(/--package must be com\.whatsapp\.w4b or com\.whatsapp/);
    expect(() => parseRecWaArgs(['business', '--package'])).toThrow(/--package must be/);
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run from `v2/`: `pnpm --filter @jeeta/phone-experiments exec jest --config jest.config.cjs src/rec/record.wa.spec.ts`
Expected: FAIL — `TypeError: (0 , _record.parseRecWaArgs) is not a function`.

- [ ] **Step 3: Implement**

`v2/experiments/phone/src/rec/record.ts` — four edits, each before → after, then one addition at the end:

1. The header comment

```ts
// v2/experiments/phone/src/rec/record.ts — `node dist/run.js rec-ig business|probe [--cases photo,reaction,call,voice]`
// on the machine as jeeta-phone (runbook v2/docs/runbooks/instagram-dm.md §2). Builds the live RecDevice over the
// plan 05 helpers (adb exec-out, one Appium session) and writes the sanitised fixtures under
// <outDir>/rec-ig-<run>/fixtures/<package>/<version>/ for the owner to review and copy into the repository.
```

   →

```ts
// v2/experiments/phone/src/rec/record.ts — `node dist/run.js rec-ig business|probe [--cases photo,reaction,call,voice]`
// on the machine as jeeta-phone (runbook v2/docs/runbooks/instagram-dm.md §2) and `node dist/run.js rec-wa
// business|probe [--package <pkg>]` (plan 13, runbook v2/docs/runbooks/whatsapp.md §3). Builds the live RecDevice over
// the plan 05 helpers (adb exec-out, one Appium session) and writes the sanitised fixtures under
// <outDir>/rec-<ig|wa>-<run>/fixtures/<package>/<version>/ for the owner to review and copy into the repository.
```

2. `import { openSession } from '../lib/appium';` → `import { openSession, type Session } from '../lib/appium';`

3. `import { recordInstagram, type RecDevice } from './record-instagram';` →

```ts
import type { WaPackageName, WaRole } from './catalogue-wa';
import { recordInstagram, type RecDevice } from './record-instagram';
import { recordWhatsApp } from './record-whatsapp';
```

4. In `recIg`, replace the live device

```ts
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
```

   with

```ts
  const session = await openSession(env);
  const dev = liveRecDevice(env, session, { family: 'com.instagram', userId: a.userId });
```

5. At the end of the file add:

```ts

/** The live device of a recording session: one Appium session, adb exec-out for the rest. `family` is the package
 *  family whose notification dump the session reads (`com.instagram` for rec-ig, `com.whatsapp` for rec-wa: plan 13). */
export function liveRecDevice(env: ExpEnv, session: Session, o: { family: 'com.instagram' | 'com.whatsapp'; userId: number }): RecDevice {
  return {
    pageSource: () => session.getPageSource(),
    rawDump: () => rawUiDump(env),
    async typeIntoFocused(text) {
      const el = await session.$('//*[@focused="true"]');
      if (!(await el.isExisting())) return false;
      await el.setValue(text);
      return true;
    },
    async notificationDump() { const r = await dumpFamily(env, o.family); return r.ok ? r.text : null; },
    async openLink(url, pkg) {
      const r = await execOut(env, ['am', 'start', '--user', String(o.userId), '-W', '-a', 'android.intent.action.VIEW', '-d', url, '-p', pkg], { marker: 'Status: ok', timeoutMs: 20_000 });
      return r.ok;
    },
    sleep,
  };
}

// ---- rec-wa (plan 13) ---------------------------------------------------------------------------------------------

export interface RecWaArgs { role: WaRole; packageName: WaPackageName }

export function parseRecWaArgs(argv: readonly string[]): RecWaArgs {
  const [who, ...rest] = argv;
  if (who !== 'business' && who !== 'probe') throw new Error('usage: run.js rec-wa business|probe [--package <pkg>]');
  const i = rest.indexOf('--package');
  const role: WaRole = who === 'business' ? 'BUSINESS' : 'PROBE';
  const packageName = i < 0 ? (role === 'BUSINESS' ? 'com.whatsapp.w4b' : 'com.whatsapp') : rest[i + 1];
  if (packageName !== 'com.whatsapp.w4b' && packageName !== 'com.whatsapp') throw new Error(`--package must be com.whatsapp.w4b or com.whatsapp, not ${String(packageName)}`);
  return { role, packageName };
}

/** The fixturesRef segment rule (contracts §6.5(c)): a versionName that cannot be a directory name is refused. */
const VERSION_RE = /^[A-Za-z0-9._-]{1,40}$/;

export async function recWa(env: ExpEnv, op: Operator, argv: readonly string[]): Promise<void> {
  const a = parseRecWaArgs(argv);
  // The two numbers are typed for this run only (plan 05's names), never written to a file (spec §10.6).
  const e164 = (k: string): string => {
    const digits = need(k).replace(/\D/g, '');
    if (!/^[1-9]\d{7,14}$/.test(digits)) throw new Error(`${k} must be the account's number in international form (digits only or +E.164)`);
    return `+${digits}`;
  };
  const business = e164('EXP_BUSINESS_WA_DIGITS');
  const probe = e164('EXP_PROBE_WA_DIGITS');
  const [self, counterpart] = a.role === 'BUSINESS' ? [business, probe] : [probe, business];

  await op.step('Stop the phone service now so nothing else reads or drives the phone: sudo systemctl stop jeeta-phone');
  const active = (await host('systemctl', ['is-active', 'jeeta-phone'])).trim();
  if (active === 'active') throw new Error('jeeta-phone is still running; stop it and start the recording again');

  const versionName = (await appVersions(env, [a.packageName]))[a.packageName];
  if (!versionName) throw new Error(`${a.packageName} is not installed`);
  if (!VERSION_RE.test(versionName)) throw new Error(`unexpected versionName ${versionName} (it must match [A-Za-z0-9._-]{1,40})`);
  const info = await deviceInfo(env);
  const runId = newRunId();
  const { dir, raw } = await runDir(env, 'rec-wa', runId);
  const fixtureDir = join(dir, 'fixtures', a.packageName, versionName);
  await mkdir(fixtureDir, { recursive: true, mode: 0o700 });

  const session = await openSession(env);
  const dev = liveRecDevice(env, session, { family: 'com.whatsapp', userId: 0 });
  try {
    const manifest = await recordWhatsApp(dev, op, { raw, fixture: (name, content) => writeFile(join(fixtureDir, name), content, { mode: 0o600 }) }, {
      role: a.role, packageName: a.packageName, versionName, self, counterpart, runId,
      recordedOn: new Date().toISOString().slice(0, 10), device: { model: info.model, androidVersion: info.androidVersion },
    });
    op.say(`\nRecorded ${Object.keys(manifest.screens).length} screens and ${Object.keys(manifest.notifications).length} notification cases of ${a.packageName} ${versionName}; ${manifest.unrecorded.length} steps listed as not recorded.`);
    op.say(`Fixtures: ${fixtureDir}\nRaw captures (never copied): ${join(dir, 'raw')}\nNext: runbook whatsapp.md §3 (review, scan, copy).`);
  } finally {
    await session.deleteSession();
    op.say('Start the phone service again: sudo systemctl start jeeta-phone');
  }
}
```

`v2/experiments/phone/src/rec/record-instagram.ts` — in `interface RecDevice`, the doc comment
`  /** \`dumpsys notification --noredact p com.instagram\`, or null without the dump marker. */` →
`  /** \`dumpsys notification --noredact p <family>\` of the family the device was built for (liveRecDevice: com.instagram or com.whatsapp), or null without the dump marker. */`.

`v2/experiments/phone/src/run.ts` — four edits, each before → after:

1. The header comment's last line

```ts
// `node dist/run.js rec-ig business|probe [flags]` records an Instagram app's fixtures (plan 12 Task 12).
```

   →

```ts
// `node dist/run.js rec-ig business|probe [flags]` records an Instagram app's fixtures (plan 12 Task 12);
// `node dist/run.js rec-wa business|probe [--package <pkg>]` a WhatsApp app's (plan 13 Task 5).
```

2. `import { recIg } from './rec/record';` → `import { recIg, recWa } from './rec/record';`
3. After the `rec-ig` block

```ts
      await recIg(env, op, flags);
      return 0;
    }
```

   →

```ts
      await recIg(env, op, flags);
      return 0;
    }
    if (name === 'rec-wa') {
      // The same gate as rec-ig: read while the phone service still runs (it serves the risk acceptance).
      await requireRiskAccepted(env.healthUrl);
      await recWa(env, op, flags);
      return 0;
    }
```

4. In the usage line, `| rec-ig business|probe [--cases photo,reaction,call,voice] [--package <pkg>] [--user <n>]'); return 64; }` →
   `| rec-ig business|probe [--cases photo,reaction,call,voice] [--package <pkg>] [--user <n>] | rec-wa business|probe [--package <pkg>]'); return 64; }`

- [ ] **Step 4: Run it and see it pass; build the command**

Run from `v2/`: `pnpm --filter @jeeta/phone-experiments exec jest --config jest.config.cjs src/rec && pnpm exec tsc -b experiments/phone && pnpm --filter @jeeta/phone-experiments build && EXP_SERIAL=emulator-5554 EXP_PHONE_HEALTH_URL=http://127.0.0.1:9/health/ready node experiments/phone/dist/run.js rec-wa business < /dev/null; echo "exit $?"`

Expected: every `src/rec` suite green (`record.wa.spec.ts` `2 passed`; plan 12's `record-instagram.spec.ts` still green
on the shared live device); the build exits 0; the command refuses before touching anything — `the Meta risk
acceptance is not recorded (or the phone service is not running): …` — and prints `exit 1`. The session itself runs
only on the machine with the phone (Task 13).

- [ ] **Step 5: Commit**

Run from the repository root:

```bash
git add v2/experiments/phone/src/rec/record.ts v2/experiments/phone/src/rec/record-instagram.ts v2/experiments/phone/src/rec/record.wa.spec.ts v2/experiments/phone/src/run.ts \
  && git commit -m "feat(v2-phone): the rec-wa command on the shared recorder"
```

### Task 6: WhatsApp's screens as data — the thread parser, the chat list, the contact info, and the frame-only classifier

**Files:**
- Create: `v2/services/phone/src/domain/apps/whatsapp/wa-screens.ts`
- Create: `v2/services/phone/test/support/wa-synthetic.ts`
- Modify: `v2/services/phone/src/domain/apps/thread-queue.ts` (plan 11 Task 7; C13-4)
- Test: `v2/services/phone/src/domain/apps/whatsapp/wa-screens.spec.ts`

**Interfaces:**
- Consumes: Task 3 — `WhatsAppDriverSpec`, `WaMediaKind`, `toDriverData`, `waSpecProblems`, `WA_DOCUMENTED_RESTRICTION_TEXTS`, `cleanLabel`, `parseTimeLabel`, `phoneFromLabel`, `resolveDayLabel`; plan 11 Task 2 — `parseUiDump`, `flattenTree`, `frameNodes(tree: UiTree, messageListContainerIds: readonly string[]): UiNode[]`, `resolveChain(tree: UiTree, chain: UiSelectorChain): ChainResolution`, `type UiNode`; plan 11 Task 7 — `ThreadQueue`, `ThreadBubble`, `ChatListRow` (C13-4 adds `muted?: boolean` in this task), `BubbleDelivery` (`thread-queue.ts`); plan 11 Task 8 — `classifyScreen(pageSource: string, driver: DriverData): { screenClass: ScreenClass; dialogId: string | null }`.
- Produces: `parseWaThread(pageSource: string, spec: WhatsAppDriverSpec, today: string | null): ThreadQueue | null`; `parseWaChatList(pageSource: string, spec: WhatsAppDriverSpec): ChatListRow[] | null`; `parseWaContactNumber(pageSource: string, spec: WhatsAppDriverSpec): ContactAddress | null`; `waHeaderTitle(pageSource: string, spec: WhatsAppDriverSpec): string | null`; `waShowsNotOnWhatsApp(pageSource: string, spec: WhatsAppDriverSpec): boolean`; test support `synId(pkg: WaPackage, name: string): string`, `SYN_NUMBER_PATTERN`, `SYN_GROUP_PATTERN`, `synSpec(pkg?: WaPackage, over?: Partial<WhatsAppDriverSpec>): WhatsAppDriverSpec`, `interface SynNode`, `interface SynBubble`, `synXml(pkg: string, kids: SynNode[]): string`, `synChat(pkg, { title, days, compose }): string`, `synChatList(pkg, rows): string`, `synContactInfo(pkg, { name, number, about? }): string`, `synNotOnWhatsApp(pkg): string`.

Spec §7.5 "Gözlem defteri" (day separators and minute labels give each bubble its position; ordinal within a minute),
"Karşı tarafın kimliği" (an unsaved contact's header is the number; a saved contact's is a name), "Sürücüler" (the
classifier and the restriction detector read only app-frame nodes — "Aksi hâlde 'Hesabınız geçici olarak kısıtlandı'
yazan bir müşteri mesajı kanalı herkes için durdururdu"); C11-5, C13-4. Every id in this task's tests is SYNTHETIC
(`<package>:id/syn_…`, built by `wa-synthetic.ts`): it proves the parsers' logic; Task 14 proves the same code on the
recorded screens. Direction is structural: a row with a delivery icon is ours (OUTBOUND), any other row is the
customer's; a deleted bubble is `DELETE` with empty text, an edited one `EDIT`, a "Read more" one `textTruncated`.

- [ ] **Step 1: Write the failing test**

`v2/services/phone/test/support/wa-synthetic.ts` (test support, created with the test):

```ts
// v2/services/phone/test/support/wa-synthetic.ts — a SYNTHETIC WhatsApp-shaped spec and screen builder for the driver's
// unit and flow tests. Every id here is invented for tests and carries the `syn_` prefix: the production spec is only
// ever derived from recorded, sanitised dumps (test/recorded/whatsapp/derive-wa-spec.ts, Tasks 8 and 14). Synthetic only.
import { WA_DOCUMENTED_RESTRICTION_TEXTS, type WaPackage, type WhatsAppDriverSpec } from '../../src/domain/apps/whatsapp/wa-spec';

export const synId = (pkg: WaPackage, name: string): string => `${pkg}:id/syn_${name}`;
const byId = (pkg: WaPackage, name: string) => [{ strategy: 'resource-id' as const, value: synId(pkg, name) }];

/** The synthetic notification id shape: "<digits>@syn.invalid" (1:1) and "<n>-<m>@syn-group.invalid" (group). */
export const SYN_NUMBER_PATTERN = '^(\\d{8,15})@syn\\.invalid$';
export const SYN_GROUP_PATTERN = '@syn-group\\.invalid$';

export function synSpec(pkg: WaPackage = 'com.whatsapp.w4b', over: Partial<WhatsAppDriverSpec> = {}): WhatsAppDriverSpec {
  const id = (n: string): string => synId(pkg, n);
  return {
    packageName: pkg,
    versionName: '9.9.9-syn',
    selectors: { composeField: byId(pkg, 'compose'), messageList: byId(pkg, 'messages'), chatTitle: byId(pkg, 'title') },
    screens: [
      { screenClass: 'CONTACT_INFO', frameResourceIds: [id('info_root')], frameTexts: [] },
      { screenClass: 'SETTINGS_SENSITIVE', frameResourceIds: [id('settings_root')], frameTexts: [] },
      { screenClass: 'CHAT', frameResourceIds: [id('compose')], frameTexts: [] },
      { screenClass: 'CHAT_LIST', frameResourceIds: [id('chat_list')], frameTexts: [] },
    ],
    dialogs: [],
    restrictionTexts: WA_DOCUMENTED_RESTRICTION_TEXTS,
    loggedOutNotificationTexts: ['Syn logged out notice'],
    notOnWhatsAppTexts: ['Syn number is not on WhatsApp'],
    messageListContainerIds: [id('messages'), id('chat_list'), id('header'), id('info_card')],
    chatPaneResourceId: id('messages'),
    thread: {
      titleId: id('title'), rowIds: [id('row')], textIds: [id('text')], captionIds: [id('caption')], timeIds: [id('time')],
      statusIds: [id('status')], daySeparatorIds: [id('day')], groupMarkerIds: [id('sender')], readMoreIds: [id('read_more')],
      readMoreTexts: [], media: [{ kind: 'image', ids: [id('image')] }, { kind: 'voice-note', ids: [id('voice')] }],
      deletedTexts: ['Syn message deleted'], editedTexts: ['Syn edited'],
    },
    chatList: { listId: id('chat_list'), rowId: id('list_row'), titleId: id('list_title'), previewId: id('list_preview'), timeId: id('list_time'), mutedIds: [id('list_muted')] },
    contactInfoNumberIds: [id('info_number')],
    delivery: { clock: ['Syn pending'], sent: ['Syn sent'], delivered: ['Syn delivered'], read: ['Syn read'], failed: ['Syn failed'] },
    dates: { today: ['TODAY'], yesterday: ['YESTERDAY'], numericOrder: 'MDY' },
    notifications: {
      keyField: 'shortcut', numberPattern: SYN_NUMBER_PATTERN, groupFlag: 'isGroupConversation', groupKeyPattern: SYN_GROUP_PATTERN,
      ignoreChannelIds: ['syn_status'], callChannelIds: ['syn_calls'],
      media: [{ kind: 'image', prefix: '📷 ', placeholders: ['📷 Photo'] }, { kind: 'voice-note', prefix: '🎤 ', placeholders: ['🎤 Voice message'] }],
      deletedTexts: ['Syn message deleted'], reactionPrefixes: ['Syn reacted '], editPrefixes: ['Syn edited: '],
    },
    ...over,
  };
}

// ── screen builder ─────────────────────────────────────────────────────────────────────────
export interface SynNode { id?: string; text?: string; desc?: string; cls?: string; pkg?: string; b?: [number, number, number, number]; kids?: SynNode[] }
const esc = (s: string): string => s.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;').replace(/\n/g, '&#10;');

/** `uiautomator dump` XML of the given nodes under one frame (index paths follow the array order). */
export function synXml(pkg: string, kids: SynNode[]): string {
  const w = (n: SynNode, i: number): string => {
    const b = n.b ?? [0, 0, 1080, 100];
    const a = `index="${i}" text="${esc(n.text ?? '')}" resource-id="${n.id ?? ''}" class="${n.cls ?? 'android.widget.TextView'}" package="${n.pkg ?? pkg}" content-desc="${esc(n.desc ?? '')}" checkable="false" checked="false" clickable="true" enabled="true" focusable="true" focused="false" scrollable="false" long-clickable="false" password="false" selected="false" bounds="[${b[0]},${b[1]}][${b[2]},${b[3]}]"`;
    return n.kids && n.kids.length > 0 ? `<node ${a}>${n.kids.map(w).join('')}</node>` : `<node ${a} />`;
  };
  return `<?xml version='1.0' encoding='UTF-8' standalone='yes' ?><hierarchy rotation="0">${w({ cls: 'android.widget.FrameLayout', pkg, b: [0, 0, 1080, 2400], kids }, 0)}</hierarchy>`;
}

export interface SynBubble { direction: 'INBOUND' | 'OUTBOUND'; text: string; time: string; status?: string; media?: 'image' | 'voice'; caption?: string; sender?: string; readMore?: boolean; edited?: boolean }

/** A chat screen of the synthetic spec: header, day separators, rows, compose field and Send button. */
export function synChat(pkg: WaPackage, o: { title: string; days: Array<{ label: string; bubbles: SynBubble[] }>; compose?: string }): string {
  const id = (n: string): string => synId(pkg, n);
  let y = 300;
  const rows: SynNode[] = [];
  for (const d of o.days) {
    rows.push({ id: id('day'), text: d.label, b: [0, y, 1080, y + 40] });
    y += 40;
    for (const m of d.bubbles) {
      const kids: SynNode[] = [];
      if (m.sender !== undefined) kids.push({ id: id('sender'), text: m.sender });
      if (m.media === 'image') kids.push({ id: id('image'), desc: '' });
      if (m.media === 'voice') kids.push({ id: id('voice'), desc: '' });
      if (m.caption !== undefined) kids.push({ id: id('caption'), text: m.caption });
      if (m.media === undefined) kids.push({ id: id('text'), text: m.text });
      if (m.readMore === true) kids.push({ id: id('read_more'), text: 'Read more' });
      if (m.edited === true) kids.push({ text: 'Syn edited' });
      kids.push({ id: id('time'), text: m.time });
      if (m.direction === 'OUTBOUND') kids.push({ id: id('status'), desc: m.status ?? 'Syn read' });
      rows.push({ id: id('row'), cls: 'android.widget.LinearLayout', b: [0, y, 1080, y + 80], kids });
      y += 80;
    }
  }
  return synXml(pkg, [
    { id: id('header'), cls: 'android.widget.LinearLayout', b: [0, 80, 1080, 220], kids: [{ id: id('title'), text: o.title, b: [100, 80, 800, 220] }] },
    { id: id('messages'), cls: 'android.widget.ListView', b: [0, 220, 1080, 2100], kids: rows },
    { id: id('compose'), cls: 'android.widget.EditText', text: o.compose ?? '', b: [0, 2100, 900, 2300] },
    { id: id('send'), cls: 'android.widget.ImageButton', desc: 'Syn send', b: [900, 2100, 1080, 2300] },
  ]);
}

export interface SynListRow { title: string; preview: string; time: string; muted?: boolean }
export function synChatList(pkg: WaPackage, rows: SynListRow[]): string {
  const id = (n: string): string => synId(pkg, n);
  return synXml(pkg, [
    { id: id('tabs'), text: 'Chats', b: [0, 80, 1080, 200] },
    { id: id('chat_list'), cls: 'android.widget.ListView', b: [0, 200, 1080, 2400], kids: rows.map((r, i) => ({
      id: id('list_row'), cls: 'android.widget.LinearLayout', b: [0, 200 + i * 150, 1080, 350 + i * 150] as [number, number, number, number], kids: [
        { id: id('list_title'), text: r.title }, { id: id('list_preview'), text: r.preview }, { id: id('list_time'), text: r.time },
        ...(r.muted === true ? [{ id: id('list_muted'), desc: '' }] : []),
      ],
    })) },
  ]);
}

export function synContactInfo(pkg: WaPackage, o: { name: string; number: string | null; about?: string }): string {
  const id = (n: string): string => synId(pkg, n);
  return synXml(pkg, [
    { id: id('info_root'), cls: 'android.widget.ScrollView', b: [0, 80, 1080, 2400], kids: [
      { id: id('info_card'), cls: 'android.widget.LinearLayout', kids: [
        { id: id('info_name'), text: o.name }, ...(o.about === undefined ? [] : [{ id: id('info_about'), text: o.about }]),
      ] },
      ...(o.number === null ? [] : [{ id: id('info_number'), text: o.number }]),
    ] },
  ]);
}

export const synNotOnWhatsApp = (pkg: WaPackage): string =>
  synXml(pkg, [{ id: synId(pkg, 'dialog_message'), text: 'Syn number is not on WhatsApp.' }, { id: synId(pkg, 'dialog_ok'), text: 'OK' }]);
```

`v2/services/phone/src/domain/apps/whatsapp/wa-screens.spec.ts`:

```ts
// v2/services/phone/src/domain/apps/whatsapp/wa-screens.spec.ts — the parsers on the SYNTHETIC spec (synthetic data).
import { synChat, synChatList, synContactInfo, synNotOnWhatsApp, synSpec } from '../../../../test/support/wa-synthetic';
import { classifyScreen } from '../../screens/classify-screen';
import { parseWaChatList, parseWaContactNumber, parseWaThread, waHeaderTitle, waShowsNotOnWhatsApp } from './wa-screens';
import { toDriverData, waSpecProblems } from './wa-spec';

const PKG = 'com.whatsapp.w4b' as const;
const SPEC = synSpec(PKG);
const TODAY = '2026-10-07';

describe('parseWaThread (spec §7.5 "konuşma kuyruğu")', () => {
  it('reads direction, day, minute, ordinal, delivery, media, caption and the compose text', () => {
    const page = synChat(PKG, {
      title: 'Kaya', compose: 'taslak',
      days: [
        { label: 'YESTERDAY', bubbles: [{ direction: 'INBOUND', text: 'Merhaba', time: '9:05 PM' }] },
        { label: 'TODAY', bubbles: [
          { direction: 'INBOUND', text: 'Merhaba', time: '10:00' },
          { direction: 'INBOUND', text: 'Merhaba', time: '10:00' },
          { direction: 'OUTBOUND', text: 'Buyurun', time: '10:01', status: 'Syn sent' },
          { direction: 'OUTBOUND', text: 'Bekliyor', time: '10:01', status: 'Syn pending' },
          { direction: 'INBOUND', text: '', time: '10:02', media: 'image', caption: 'fatura' },
          { direction: 'INBOUND', text: '', time: '10:03', media: 'voice' },
        ] },
      ],
    });
    const q = parseWaThread(page, SPEC, TODAY);
    expect(q).toMatchObject({ title: 'Kaya', identity: null, isGroup: false, composeText: 'taslak' });
    expect(q?.bubbles.map((b) => [b.direction, b.kind, b.mediaKind, b.text, b.day, b.minute, b.ordinalInMinute, b.delivery])).toEqual([
      ['INBOUND', 'TEXT', null, 'Merhaba', '2026-10-06', '21:05', 0, null],
      ['INBOUND', 'TEXT', null, 'Merhaba', '2026-10-07', '10:00', 0, null],
      ['INBOUND', 'TEXT', null, 'Merhaba', '2026-10-07', '10:00', 1, null],
      ['OUTBOUND', 'TEXT', null, 'Buyurun', '2026-10-07', '10:01', 0, 'sent'],
      ['OUTBOUND', 'TEXT', null, 'Bekliyor', '2026-10-07', '10:01', 1, 'clock'],
      ['INBOUND', 'MEDIA', 'image', 'fatura', '2026-10-07', '10:02', 0, null],
      ['INBOUND', 'MEDIA', 'voice-note', '', '2026-10-07', '10:03', 0, null],
    ]);
  });

  it('an unsaved contact\'s number in the header is the identity; a group never has one; deletions, edits and cut texts are marked', () => {
    const unsaved = parseWaThread(synChat(PKG, { title: '+90 500 000 00 02', days: [{ label: 'TODAY', bubbles: [
      { direction: 'INBOUND', text: 'Syn message deleted', time: '10:00' },
      { direction: 'INBOUND', text: 'yeni metin', time: '10:01', edited: true },
      { direction: 'INBOUND', text: 'uzun', time: '10:02', readMore: true },
    ] }] }), SPEC, TODAY);
    expect(unsaved?.identity).toEqual({ kind: 'PHONE_E164', value: '+905000000002' });
    expect(unsaved?.bubbles.map((b) => [b.kind, b.text, b.textTruncated])).toEqual([['DELETE', '', false], ['EDIT', 'yeni metin', false], ['TEXT', 'uzun', true]]);
    const group = parseWaThread(synChat(PKG, { title: '+90 500 000 00 02', days: [{ label: 'TODAY', bubbles: [{ direction: 'INBOUND', text: 'x', time: '10:00', sender: 'Ali' }] }] }), SPEC, TODAY);
    expect(group).toMatchObject({ isGroup: true, identity: null });
  });

  it('is null on a page that is not a chat', () => {
    expect(parseWaThread(synChatList(PKG, []), SPEC, TODAY)).toBeNull();
    expect(parseWaThread('ERROR: could not get idle state.', SPEC, TODAY)).toBeNull();
  });
});

describe('parseWaChatList, parseWaContactNumber, waShowsNotOnWhatsApp', () => {
  it('reads rows with title, preview, a 24 h time, the muted icon, and a key only for a number title', () => {
    const rows = parseWaChatList(synChatList(PKG, [
      { title: 'Kaya', preview: 'Merhaba', time: '9:05 PM', muted: true },
      { title: '+90 500 000 00 02', preview: 'Selam', time: 'Yesterday' },
    ]), SPEC);
    expect(rows?.map((r) => [r.conversationKey, r.title, r.previewText, r.timeLabel, r.muted, r.isGroup])).toEqual([
      [null, 'Kaya', 'Merhaba', '21:05', true, false],
      ['wa:905000000002', '+90 500 000 00 02', 'Selam', 'Yesterday', false, false],
    ]);
    expect(parseWaChatList(synChatList(PKG, [{ title: '+90 500 000 00 02', preview: 'x', time: '10:00' }]), { ...SPEC, notifications: { ...SPEC.notifications, numberPattern: null } })?.[0]?.conversationKey).toBeNull();
    expect(parseWaChatList(synContactInfo(PKG, { name: 'Kaya', number: null }), SPEC)).toBeNull();
  });

  it('reads the number on the contact-info screen and the header title; spots "not on WhatsApp" only in the app frame', () => {
    expect(parseWaContactNumber(synContactInfo(PKG, { name: 'Kaya', number: '+90 500 000 00 02' }), SPEC)).toEqual({ kind: 'PHONE_E164', value: '+905000000002' });
    expect(parseWaContactNumber(synContactInfo(PKG, { name: 'Kaya', number: null }), SPEC)).toBeNull();
    expect(waHeaderTitle(synChat(PKG, { title: 'Kaya', days: [] }), SPEC)).toBe('Kaya');
    expect(waShowsNotOnWhatsApp(synNotOnWhatsApp(PKG), SPEC)).toBe(true);
    const bubble = synChat(PKG, { title: 'Kaya', days: [{ label: 'TODAY', bubbles: [{ direction: 'INBOUND', text: 'Syn number is not on WhatsApp', time: '10:00' }] }] });
    expect(waShowsNotOnWhatsApp(bubble, SPEC)).toBe(false);
  });
});

describe('the classifier on WhatsApp-shaped screens (spec §7.5: frame nodes only)', () => {
  const data = toDriverData(SPEC);
  it('the synthetic spec is usable', () => { expect(waSpecProblems(SPEC)).toEqual([]); });
  it('a restriction text in a bubble, a list preview, a contact name or an about line halts nothing', () => {
    const phrase = 'Your account is restricted right now';
    expect(classifyScreen(synChat(PKG, { title: phrase, days: [{ label: 'TODAY', bubbles: [{ direction: 'INBOUND', text: phrase, time: '10:00' }] }] }), data).screenClass).toBe('CHAT');
    expect(classifyScreen(synChatList(PKG, [{ title: phrase, preview: phrase, time: '10:00' }]), data).screenClass).toBe('CHAT_LIST');
    expect(classifyScreen(synContactInfo(PKG, { name: phrase, number: '+90 500 000 00 02', about: phrase }), data).screenClass).toBe('CONTACT_INFO');
  });
  it('the same text in the app frame is a RESTRICTION screen', () => {
    expect(classifyScreen(synXmlBanner(), data).screenClass).toBe('RESTRICTION');
  });
});

function synXmlBanner(): string {
  return synChatList(PKG, []).replace('text="Chats"', 'text="Your account is restricted right now"');
}
```

- [ ] **Step 2: Run it and see it fail**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/domain/apps/whatsapp/wa-screens.spec.ts`
Expected: FAIL with `Cannot find module './wa-screens' from 'src/domain/apps/whatsapp/wa-screens.spec.ts'`.

- [ ] **Step 3: Implement**

`v2/services/phone/src/domain/apps/thread-queue.ts` (C13-4): in `interface ChatListRow`, after the line
`  handle: string;` add:

```ts
  /** The row shows the app's muted-chat icon (C13-4; spec §7.5 "sessize alınmış iş sohbeti bir alarm durumudur").
   *  Absent when the driver cannot tell. */
  muted?: boolean;
```

`v2/services/phone/src/domain/apps/whatsapp/wa-screens.ts`:

```ts
// v2/services/phone/src/domain/apps/whatsapp/wa-screens.ts — WhatsApp's screens as data (spec §7.5 "konuşma kuyruğu
// ayrıştırıcısı"): the conversation queue of an open chat, the chat list, the number on the contact-info screen. Every
// id comes from the version's WhatsAppDriverSpec. Pure.
import type { ContactAddress } from '@jeeta/contracts';
import type { BubbleDelivery, ChatListRow, ThreadBubble, ThreadQueue } from '../thread-queue';
import { flattenTree, frameNodes, parseUiDump, resolveChain, type UiNode } from '../../ui/ui-dump';
import { cleanLabel, parseTimeLabel, phoneFromLabel, resolveDayLabel } from './wa-labels';
import type { WhatsAppDriverSpec, WaMediaKind } from './wa-spec';

const descendants = (n: UiNode): UiNode[] => n.children.flatMap((c) => [c, ...descendants(c)]);
const firstWithId = (nodes: readonly UiNode[], ids: readonly string[]): UiNode | undefined => nodes.find((n) => ids.includes(n.resourceId));
const DELIVERY_ORDER: readonly BubbleDelivery[] = ['clock', 'sent', 'delivered', 'read', 'failed'];

/** The delivery state of an OUTBOUND row from its status icon's content-desc; null when the literal is unknown. */
function deliveryOf(status: UiNode, spec: WhatsAppDriverSpec): BubbleDelivery | null {
  const desc = cleanLabel(status.contentDesc);
  return DELIVERY_ORDER.find((d) => spec.delivery[d].some((lit) => cleanLabel(lit) === desc)) ?? null;
}

function mediaKindOf(row: readonly UiNode[], spec: WhatsAppDriverSpec): WaMediaKind | null {
  return spec.thread.media.find((m) => row.some((n) => m.ids.includes(n.resourceId)))?.kind ?? null;
}

/** The open chat's conversation queue: header, bubbles oldest first with their device-local day and minute, the compose
 *  field. `today` is the device-local date of the read ('YYYY-MM-DD'; null = unknown, day separators that need it stay
 *  null). Null when the page is not a chat of this app. */
export function parseWaThread(pageSource: string, spec: WhatsAppDriverSpec, today: string | null): ThreadQueue | null {
  const tree = parseUiDump(pageSource);
  if (tree === null) return null;
  const all = flattenTree(tree);
  const list = resolveChain(tree, spec.selectors.messageList);
  const titleNode = firstWithId(all, [spec.thread.titleId]);
  if (list.kind !== 'found' || titleNode === undefined) return null;
  const t = spec.thread;
  const title = cleanLabel(titleNode.text) === '' ? null : cleanLabel(titleNode.text);
  const number = phoneFromLabel(title);
  const bubbles: ThreadBubble[] = [];
  const perMinute = new Map<string, number>();
  let day: string | null = null;
  let isGroup = false;
  const inList = descendants(list.node);
  for (const node of inList) {
    if (t.daySeparatorIds.includes(node.resourceId)) { day = resolveDayLabel(node.text, spec.dates, today); continue; }
    if (!t.rowIds.includes(node.resourceId)) continue;
    if (inList.some((other) => other !== node && t.rowIds.includes(other.resourceId) && node.path.startsWith(`${other.path}/`))) continue;   // a row inside a row
    const row = descendants(node);
    if (row.some((n) => t.groupMarkerIds.includes(n.resourceId))) isGroup = true;
    const status = firstWithId(row, t.statusIds);
    const textNode = firstWithId(row, t.textIds);
    const captionNode = firstWithId(row, t.captionIds);
    const timeNode = firstWithId(row, t.timeIds);
    const minute = timeNode === undefined ? null : parseTimeLabel(timeNode.text);
    const mediaKind = mediaKindOf(row, spec);
    const rawText = textNode?.text ?? captionNode?.text ?? '';
    const deleted = t.deletedTexts.some((d) => cleanLabel(d) === cleanLabel(rawText));
    const edited = row.some((n) => t.editedTexts.includes(cleanLabel(n.text)));
    const truncated = row.some((n) => t.readMoreIds.includes(n.resourceId) || (n.text !== '' && t.readMoreTexts.includes(cleanLabel(n.text))));
    const key = `${day ?? ''}|${minute ?? ''}`;
    const ordinal = perMinute.get(key) ?? 0;
    perMinute.set(key, ordinal + 1);
    bubbles.push({
      direction: status === undefined ? 'INBOUND' : 'OUTBOUND',
      kind: deleted ? 'DELETE' : edited ? 'EDIT' : mediaKind !== null ? 'MEDIA' : 'TEXT',
      mediaKind: deleted ? null : mediaKind,
      text: deleted ? '' : rawText,
      textTruncated: truncated,
      day, minute, ordinalInMinute: ordinal,
      delivery: status === undefined ? null : deliveryOf(status, spec),
      senderLabel: null,
    });
  }
  const compose = resolveChain(tree, spec.selectors.composeField);
  const identity: ContactAddress | null = number === null || isGroup ? null : { kind: 'PHONE_E164', value: number };
  return {
    title, identity, isGroup, isMessageRequest: false, bubbles,
    composeText: compose.kind === 'found' ? compose.node.text : null,
  };
}

/** The chat list's rows (spec §7.5 "Süpürme": the row's last-message preview and time, never the unread badge). A
 *  row's conversationKey is `wa:<digits>` only when its title is a number and the notifications key threads by number
 *  (C13-3); a named row has none. Null when the page is not this app's chat list. */
export function parseWaChatList(pageSource: string, spec: WhatsAppDriverSpec): ChatListRow[] | null {
  const tree = parseUiDump(pageSource);
  if (tree === null) return null;
  const all = flattenTree(tree);
  const list = firstWithId(all, [spec.chatList.listId]);
  if (list === undefined) return null;
  const c = spec.chatList;
  return descendants(list).filter((n) => n.resourceId === c.rowId).map((row) => {
    const kids = descendants(row);
    const text = (id: string): string => cleanLabel(kids.find((k) => k.resourceId === id)?.text ?? '');
    const title = text(c.titleId);
    const number = phoneFromLabel(title);
    const time = text(c.timeId);
    return {
      conversationKey: number !== null && spec.notifications.numberPattern !== null ? `wa:${number.slice(1)}` : null,
      title, previewText: text(c.previewId), timeLabel: parseTimeLabel(time) ?? time,
      isGroup: false, handle: row.path, muted: kids.some((k) => c.mutedIds.includes(k.resourceId)),
    };
  });
}

/** The number the contact-info screen shows (spec §7.5 "kişi bilgisi ekranındaki numara"), or null. */
export function parseWaContactNumber(pageSource: string, spec: WhatsAppDriverSpec): ContactAddress | null {
  const tree = parseUiDump(pageSource);
  if (tree === null) return null;
  for (const n of flattenTree(tree)) {
    if (!spec.contactInfoNumberIds.includes(n.resourceId)) continue;
    const e164 = phoneFromLabel(n.text);
    if (e164 !== null) return { kind: 'PHONE_E164', value: e164 };
  }
  return null;
}

/** The header title of an open chat (cleaned), or null. */
export function waHeaderTitle(pageSource: string, spec: WhatsAppDriverSpec): string | null {
  const tree = parseUiDump(pageSource);
  const node = tree === null ? undefined : firstWithId(flattenTree(tree), [spec.thread.titleId]);
  return node === undefined || cleanLabel(node.text) === '' ? null : cleanLabel(node.text);
}

/** True when the page's app frame (never a bubble) shows WhatsApp's "not on WhatsApp" message (a wa.me link to a
 *  number without an account). */
export function waShowsNotOnWhatsApp(pageSource: string, spec: WhatsAppDriverSpec): boolean {
  const tree = parseUiDump(pageSource);
  if (tree === null) return false;
  const wanted = spec.notOnWhatsAppTexts.map((t) => cleanLabel(t).toLowerCase());
  return frameNodes(tree, spec.messageListContainerIds).some((n) => wanted.some((w) => w !== '' && cleanLabel(n.text).toLowerCase().includes(w)));
}
```

- [ ] **Step 4: Run it and see it pass**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/domain/apps/whatsapp && pnpm exec tsc -b services/phone`
Expected: `Tests: 12 passed, 12 total` (8 new); `tsc -b` prints nothing.

- [ ] **Step 5: Commit**

Run from the repository root:

```bash
git add v2/services/phone/src/domain/apps/whatsapp/wa-screens.ts v2/services/phone/src/domain/apps/whatsapp/wa-screens.spec.ts \
  v2/services/phone/test/support/wa-synthetic.ts v2/services/phone/src/domain/apps/thread-queue.ts \
  && git commit -m "feat(v2-phone): parse WhatsApp's chat, chat list and contact info, and classify only the app frame"
```

### Task 7: WhatsApp notifications — the thread key, the message kinds and the passive logout notice

**Files:**
- Create: `v2/services/phone/src/domain/apps/whatsapp/wa-notifications.ts`
- Test: `v2/services/phone/src/domain/apps/whatsapp/wa-notifications.spec.ts`

**Interfaces:**
- Consumes: Task 3 — `WhatsAppDriverSpec`, `cleanLabel`, `phoneFromLabel`; Task 6 — `synSpec` (test); plan 11 Task 4 — `isNotificationTruncated(text: string): boolean` (`src/domain/observations/text.ts`); plan 11 Task 6 — `type RecordMessage` (`src/domain/notifications/candidates.ts`); `NotificationRecord`, `ContactAddress`, `MediaMarker`, `ObservationKind`, `ThreadKeySource` from `@jeeta/contracts`.
- Produces: `interface WaThreadKey { conversationKey: string; keySource: ThreadKeySource; identity: ContactAddress | null; title: string | null; isGroup: boolean; isMessageRequest: boolean }`; `interface WaMessageShape { direction: 'INBOUND' | 'OUTBOUND'; kind: ObservationKind; media: MediaMarker | null; targetText: string | null; text: string; textTruncated: boolean }`; `waThreadKeyOf(record: NotificationRecord, spec: WhatsAppDriverSpec): WaThreadKey | 'ignore' | null`; `classifyWaMessage(message: RecordMessage, record: NotificationRecord, spec: WhatsAppDriverSpec): WaMessageShape`; `isWaLoggedOutNotice(record: NotificationRecord, spec: WhatsAppDriverSpec): boolean`; `waCannotReproduce(text: string): boolean`.

Spec §7.5 "Gelen mesaj" (the notification dump is the inbound source; the stable conversation key comes from it),
"Gözlem türü" (TEXT, MEDIA, EDIT, DELETE, REACTION, CALL), "Karşı tarafın kimliği" (a number in the key is a strong
identity; a saved contact's key without a number is weak), §10.3 (groups never automated); C13-3, C11-9. Which field
carries the id (`keyField`), the shape of a number inside it (`numberPattern`, exactly one capture group), the group
signs and the media/deleted/reaction/edit texts are fields of the recorded spec (Task 14 fills them into the manifest
from the sanitised `notif-<case>.txt` files and experiment 2); the synthetic values in the test use `@syn.invalid` ids. Text-fidelity gate 9
(contracts §6.5(c)): a body the `wa.me` path cannot carry exactly — a C0 control other than the newline, `\r`, a tab,
DEL or a lone surrogate — is refused up front (`TEXT_FIDELITY`), never altered.

- [ ] **Step 1: Write the failing test**

`v2/services/phone/src/domain/apps/whatsapp/wa-notifications.spec.ts`:

```ts
// v2/services/phone/src/domain/apps/whatsapp/wa-notifications.spec.ts — synthetic records only (spec §10.6).
import type { NotificationRecord } from '@jeeta/contracts';
import { synSpec } from '../../../../test/support/wa-synthetic';
import { classifyWaMessage, isWaLoggedOutNotice, waCannotReproduce, waThreadKeyOf } from './wa-notifications';

const SPEC = synSpec('com.whatsapp.w4b');
const rec = (over: Partial<NotificationRecord> = {}): NotificationRecord => ({
  key: '0|com.whatsapp.w4b|7|t|10123', packageName: 'com.whatsapp.w4b', userId: 0, postedAtMs: 0, whenMs: null, channelId: 'syn_msgs',
  category: 'msg', isGroupSummary: false, isGroupConversation: false, shortcutId: '905000000002@syn.invalid', tag: null, title: 'Kaya',
  conversationTitle: null, text: 'x', selfDisplayName: 'Ben', messages: [], extras: {}, ...over,
});
const msg = (text: string, own = false) => ({ text, timeMs: 1, sender: own ? null : 'Kaya', senderKey: null, own });

describe('waThreadKeyOf (C13-3, spec §7.5 "kararlı konuşma anahtarı")', () => {
  it('a number in the stable id keys the thread by number with a strong identity', () => {
    expect(waThreadKeyOf(rec(), SPEC)).toEqual({ conversationKey: 'wa:905000000002', keySource: 'NOTIFICATION_SHORTCUT', identity: { kind: 'PHONE_E164', value: '+905000000002' }, title: 'Kaya', isGroup: false, isMessageRequest: false });
  });
  it('an id without a number keeps the thread weak (WEAK_IDENTITY) unless the title is a number', () => {
    expect(waThreadKeyOf(rec({ shortcutId: 'opaque-77@syn-other.invalid' }), SPEC)).toMatchObject({ conversationKey: 'wa-id:opaque-77@syn-other.invalid', identity: null });
    expect(waThreadKeyOf(rec({ shortcutId: 'opaque-77@syn-other.invalid', title: '+90 500 000 00 03' }), SPEC)).toMatchObject({ conversationKey: 'wa-id:opaque-77@syn-other.invalid', identity: { kind: 'PHONE_E164', value: '+905000000003' } });
  });
  it('groups are never 1:1 (flag or id shape); status channels are ignored; no stable id is null (C11-9)', () => {
    expect(waThreadKeyOf(rec({ isGroupConversation: true }), SPEC)).toMatchObject({ isGroup: true, identity: null });
    const byShape = { ...SPEC, notifications: { ...SPEC.notifications, groupFlag: 'not-marked' as const } };
    expect(waThreadKeyOf(rec({ shortcutId: '1-2@syn-group.invalid' }), byShape)).toMatchObject({ isGroup: true, identity: null });
    expect(waThreadKeyOf(rec({ channelId: 'syn_status' }), SPEC)).toBe('ignore');
    expect(waThreadKeyOf(rec({ shortcutId: null }), SPEC)).toBeNull();
    expect(waThreadKeyOf(rec(), { ...SPEC, notifications: { ...SPEC.notifications, keyField: 'tag' } })).toBeNull();
  });
});

describe('classifyWaMessage (spec §7.5 "Gözlem türü")', () => {
  it('text, own messages, media with and without a caption, deletions, reactions, edits and calls', () => {
    expect(classifyWaMessage(msg('Merhaba'), rec(), SPEC)).toEqual({ direction: 'INBOUND', kind: 'TEXT', media: null, targetText: null, text: 'Merhaba', textTruncated: false });
    expect(classifyWaMessage(msg('Biz', true), rec(), SPEC)).toMatchObject({ direction: 'OUTBOUND', kind: 'TEXT' });
    expect(classifyWaMessage(msg('📷 fatura'), rec(), SPEC)).toMatchObject({ kind: 'MEDIA', media: { kind: 'image', caption: 'fatura' }, text: 'fatura' });
    expect(classifyWaMessage(msg('📷 Photo'), rec(), SPEC)).toMatchObject({ kind: 'MEDIA', media: { kind: 'image', caption: null }, text: '' });
    expect(classifyWaMessage(msg('🎤 Voice message'), rec(), SPEC)).toMatchObject({ kind: 'MEDIA', media: { kind: 'voice-note', caption: null } });
    expect(classifyWaMessage(msg('Syn message deleted'), rec(), SPEC)).toMatchObject({ kind: 'DELETE', text: '' });
    expect(classifyWaMessage(msg('Syn reacted 👍 to: Merhaba'), rec(), SPEC)).toMatchObject({ kind: 'REACTION' });
    expect(classifyWaMessage(msg('Syn edited: yeni'), rec(), SPEC)).toMatchObject({ kind: 'EDIT', text: 'yeni' });
    expect(classifyWaMessage(msg('Missed voice call'), rec({ channelId: 'syn_calls' }), SPEC)).toMatchObject({ kind: 'CALL' });
    expect(classifyWaMessage(msg('a'.repeat(1_024)), rec(), SPEC).textTruncated).toBe(true);
  });
  it('the passive logout notice, and texts the wa.me path cannot carry (gate 9 TEXT_FIDELITY)', () => {
    expect(isWaLoggedOutNotice(rec({ text: 'Syn logged out notice: open the app' }), SPEC)).toBe(true);
    expect(isWaLoggedOutNotice(rec(), SPEC)).toBe(false);
    expect(waCannotReproduce("Teşekkürler 🙏 $(id); 'a' & \"b\"\nikinci satır")).toBe(false);
    for (const bad of ['a\rb', 'a\u0000b', 'tab\there', 'x\ud83d']) expect(waCannotReproduce(bad)).toBe(true);
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/domain/apps/whatsapp/wa-notifications.spec.ts`
Expected: FAIL with `Cannot find module './wa-notifications'`.

- [ ] **Step 3: Implement**

`v2/services/phone/src/domain/apps/whatsapp/wa-notifications.ts`:

```ts
// v2/services/phone/src/domain/apps/whatsapp/wa-notifications.ts — what a WhatsApp notification record means (spec §7.5
// "Gelen mesaj", "Gözlem türü", "Grup konuşmaları", "Karşı tarafın kimliği"), from the version's recorded spec. Pure.
import type { ContactAddress, MediaMarker, NotificationRecord, ObservationKind, ThreadKeySource } from '@jeeta/contracts';
import { isNotificationTruncated } from '../../observations/text';
import type { RecordMessage } from '../../notifications/candidates';
import { cleanLabel, phoneFromLabel } from './wa-labels';
import type { WhatsAppDriverSpec } from './wa-spec';

/** The thread key of a record (C13-3): `wa:<digits>` when the counterparty's number is known, `wa-id:<value>` for a
 *  stable id without a number (the identity stays weak until a reconciliation reads the contact info). */
export interface WaThreadKey {
  conversationKey: string; keySource: ThreadKeySource; identity: ContactAddress | null;
  title: string | null; isGroup: boolean; isMessageRequest: boolean;
}
export interface WaMessageShape {
  direction: 'INBOUND' | 'OUTBOUND'; kind: ObservationKind; media: MediaMarker | null;
  targetText: string | null; text: string; textTruncated: boolean;
}

/** The key field's value: the shortcut id, the tag, or the whole record key (D-NOTIF-STABLE-ID-WA). */
function keyValue(record: NotificationRecord, spec: WhatsAppDriverSpec): { value: string; source: ThreadKeySource } | null {
  switch (spec.notifications.keyField) {
    case 'shortcut': return record.shortcutId === null ? null : { value: record.shortcutId, source: 'NOTIFICATION_SHORTCUT' };
    case 'tag': return record.tag === null ? null : { value: record.tag, source: 'NOTIFICATION_CONVERSATION_ID' };
    case 'key': return { value: record.key, source: 'NOTIFICATION_CONVERSATION_ID' };
    case 'none': return null;
  }
}

/** Spec §7.5: groups are never automated (`android.isGroupConversation`, or the recorded group id shape); status
 *  updates and other non-conversation channels are ignored ('ignore'); a record without a stable id is null (C11-9). */
export function waThreadKeyOf(record: NotificationRecord, spec: WhatsAppDriverSpec): WaThreadKey | 'ignore' | null {
  const n = spec.notifications;
  if (record.channelId !== null && n.ignoreChannelIds.includes(record.channelId)) return 'ignore';
  const key = keyValue(record, spec);
  if (key === null) return null;
  const title = record.conversationTitle ?? record.title;
  const cleanTitle = title === null ? null : cleanLabel(title);
  // either sign is enough: a group is never answered by automation (spec §7.5, §10.3)
  const isGroup = (n.groupFlag === 'isGroupConversation' && record.isGroupConversation)
    || (n.groupKeyPattern !== null && new RegExp(n.groupKeyPattern).test(key.value));
  const digits = !isGroup && n.numberPattern !== null ? new RegExp(n.numberPattern).exec(key.value)?.[1] ?? null : null;
  if (digits !== null && /^\d{8,15}$/.test(digits)) {
    return { conversationKey: `wa:${digits}`, keySource: key.source, identity: { kind: 'PHONE_E164', value: `+${digits}` }, title: cleanTitle, isGroup: false, isMessageRequest: false };
  }
  const fromTitle = isGroup ? null : phoneFromLabel(cleanTitle);
  return {
    conversationKey: `wa-id:${key.value}`, keySource: key.source,
    identity: fromTitle === null ? null : { kind: 'PHONE_E164', value: fromTitle },
    title: cleanTitle, isGroup, isMessageRequest: false,
  };
}

/** Spec §7.5 "Gözlem türü": TEXT, MEDIA{kind, caption?}, EDIT, DELETE, REACTION, CALL — from the recorded texts. */
export function classifyWaMessage(message: RecordMessage, record: NotificationRecord, spec: WhatsAppDriverSpec): WaMessageShape {
  const n = spec.notifications;
  const direction = message.own ? 'OUTBOUND' as const : 'INBOUND' as const;
  const text = message.text;
  const base = { direction, media: null, targetText: null, text, textTruncated: isNotificationTruncated(text) };
  if (record.channelId !== null && n.callChannelIds.includes(record.channelId)) return { ...base, kind: 'CALL' };
  if (n.deletedTexts.some((d) => cleanLabel(d) === cleanLabel(text))) return { ...base, kind: 'DELETE', text: '' };
  if (n.reactionPrefixes.some((p) => text.startsWith(p))) return { ...base, kind: 'REACTION' };
  const edit = n.editPrefixes.find((p) => text.startsWith(p));
  if (edit !== undefined) return { ...base, kind: 'EDIT', text: text.slice(edit.length) };
  for (const m of n.media) {
    if (!text.startsWith(m.prefix)) continue;
    const rest = text.slice(m.prefix.length);
    const caption = m.placeholders.some((p) => cleanLabel(p) === cleanLabel(text) || cleanLabel(p) === cleanLabel(rest)) || rest.trim() === '' ? null : rest;
    return { ...base, kind: 'MEDIA', media: { kind: m.kind, caption }, text: caption ?? '' };
  }
  return { ...base, kind: 'TEXT' };
}

/** The passive logout signal (spec §7.5 "Kısıtlama ekranı"): a record whose title or text holds a recorded logout text. */
export function isWaLoggedOutNotice(record: NotificationRecord, spec: WhatsAppDriverSpec): boolean {
  const hay = `${record.title ?? ''}\n${record.text ?? ''}`.toLowerCase();
  return spec.loggedOutNotificationTexts.some((t) => t !== '' && hay.includes(t.toLowerCase()));
}

/** Gate 9 TEXT_FIDELITY (spec §7.5 "Metin sadakati"): characters a wa.me link and the compose field cannot carry
 *  exactly — control characters other than the line feed, a carriage return, a lone surrogate. Such a text is refused
 *  up front, never altered. */
export function waCannotReproduce(text: string): boolean {
  // eslint-disable-next-line no-control-regex
  return /[\u0000-\u0009\u000b-\u001f\u007f]|[\ud800-\udbff](?![\udc00-\udfff])|(?<![\ud800-\udbff])[\udc00-\udfff]/.test(text);
}
```

- [ ] **Step 4: Run it and see it pass**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/domain/apps/whatsapp && pnpm exec tsc -b services/phone`
Expected: `Tests: 17 passed, 17 total` (5 new); `tsc -b` prints nothing.

- [ ] **Step 5: Commit**

Run from the repository root:

```bash
git add v2/services/phone/src/domain/apps/whatsapp/wa-notifications.ts v2/services/phone/src/domain/apps/whatsapp/wa-notifications.spec.ts \
  && git commit -m "feat(v2-phone): key WhatsApp threads by number, keep saved contacts weak, never treat a group as one person"
```

### Task 8: Deriving a WhatsApp driver from a recording — the manifest, selector chains and `deriveWaSpec`, as test code

**Files:**
- Modify: `v2/services/phone/test/recorded/manifest.ts` (plan 12 Task 13)
- Create: `v2/services/phone/test/recorded/whatsapp/wa-manifest.ts`, `v2/services/phone/test/recorded/whatsapp/derive-chain.ts`, `v2/services/phone/test/recorded/whatsapp/derive-wa-spec.ts`, `v2/services/phone/test/recorded/whatsapp/render-wa.ts`
- Create: `v2/services/phone/test/support/wa-syn-fixtures.ts`
- Test: `v2/services/phone/test/recorded/whatsapp/derive-wa-spec.spec.ts`

**Interfaces:**
- Consumes: Task 3 — `WhatsAppDriverSpec`, `WaMediaKind`, `WA_DOCUMENTED_RESTRICTION_TEXTS`, `waSpecProblems`; Task 6 — `parseWaThread`, `synChat`, `synChatList`, `synContactInfo`, `synId`, `synNotOnWhatsApp`, `synSpec`, `synXml`; plan 11 Task 2 — `parseUiDump`, `flattenTree`, `nodeAtPath(tree, path): UiNode | null`, `matchesSelector(node, s): boolean`, `insideAny(tree, node, containerIds): boolean`; plan 11 Task 7 — `ScreenRule`, `DialogRule`, `BubbleDelivery`; plan 12 Task 13 — `RecordingManifestSchema`, `RecordingManifest`, `Recording`, `FIXTURES_ROOT` (honours `RECORDED_FIXTURES_ROOT`), `loadRecording(dir)`, `recordingsOf(pkg, root?)` (`test/recorded/manifest.ts`), `interface GeneratedNames { dataConst; packageConst; sendConst }`, `renderSelectorsModule(packageName, versionName, send, names)` (`test/recorded/render-data.ts`); `MEDIA_KINDS` from `@jeeta/contracts`.
- Produces: in `test/recorded/manifest.ts`: `interface RecordingOf<M> { dir; manifest: M; read(file) }`, `type Recording = RecordingOf<RecordingManifest>`, `type RecordingHeader`, the overloads `loadRecording(dir, schema)` and `recordingsOf(pkg, root, schema)`; in `whatsapp/wa-manifest.ts`: `LocatorSchema`, `type Locator`, `LiteralRefSchema`, `type LiteralRef`, `WaRecordingManifestSchema` (strict), `type WaManifest`, `type WaRecording`, `WA_RECORDED_PACKAGES`, `loadWaRecording(dir)`, `waRecordingsOf(pkg, root?)`, `waFiles(rec): Map<string, string>`; in `whatsapp/derive-chain.ts`: `TOKEN_RE`, `RESERVED_NUMBER_RE`, `isDateTimeLabel(v)`, `isMaskedValue(v)`, `isStableLiteral(v)`, `deriveChain(tree, node): UiSelectorChain`, `class LocatorError`, `locate(trees, role, loc): UiNode`, `nearestIdAncestor(tree, node)`; in `whatsapp/derive-wa-spec.ts`: `ANDROID_SECURITY_DIALOGS`, `class DeriveError`, `interface DerivedWaDriver { spec: WhatsAppDriverSpec; sendButton: UiSelectorChain }`, `deriveWaSpec(m: WaManifest, files: ReadonlyMap<string, string>): DerivedWaDriver`; in `whatsapp/render-wa.ts`: `WA_GENERATED`, `renderWaSpecModule(spec, names)`; test support `SYN_FIX_PKG`, `SYN_FIX_RUN`, `SYN_TOKENS`, `synFixId(name)`, `SYN_FIXTURE_FILES: Map<string, string>`, `synManifest(over?: Partial<NonNullable<WaManifest['roles']>>): WaManifest`.

Spec §7.5 "Seçiciler veri olarak tutulur" (chains: resource id → content description → text → structural), §14
"Sıralama notları" ("henüz görülmemiş bir ekranın seçicisini plana yazmak uydurmak olurdu … dökümü nasıl kaydedeceğini,
nasıl arındıracağını ve seçici zincirini ondan nasıl türeteceğini adım adım tarif eder"), §13.2 rule 8; contracts
§6.5(b), §6.5(e) "The WhatsApp driver family", D323. The derivation is **test code**: plan 12's generator runs it
(Task 14) and writes the generated modules; the service never imports it, and it imports nothing from
`v2/experiments/` — it knows the sanitiser's output by its shape only (masks of `x`/`X`/`0`/`*`, tokens
`JRC-<run id>-<nn>`, the D249 reserved block). A WhatsApp recording is loaded through plan 12's loader: `loadRecording`
and `recordingsOf` take the manifest schema as a parameter, the Instagram schema staying the default. The manifest only
**points** at recorded nodes (by resource id, by a token text, by an approved content description, or by structural
path); every id and literal of the spec is **read from** the node it points at. Derivation refuses (`DeriveError`,
naming the role) while the pointers are not filled in, when a locator finds no node or several, a needed node has no
resource id, a literal is masked (the operator did not approve it), or a screen-rule node lies inside a
customer-text container — so a rule can never match text a customer wrote. The message-list containers are the chat
list, the message list and the nearest id-carrying ancestor of every customer-text node the manifest names (the chat
header, the contact-info card). The Send chain is returned with the spec; the generator writes it into the package's
`selectors.ts` (the only place a `SEND_BUTTON_*` constant may live, plan 01c X10) and the spec module holds none.

- [ ] **Step 1: Write the failing tests**

`v2/services/phone/test/support/wa-syn-fixtures.ts` (test support, created with the tests):

```ts
// v2/services/phone/test/support/wa-syn-fixtures.ts — a SYNTHETIC fixture directory in the shape `rec-wa` produces
// (plan 13 Task 13 records the real one on the owner's phone): sanitised-looking dumps built from the synthetic spec,
// with the run's tokens JRC-<run id>-<nn> as the only message texts, and the manifest (plan 12's header + the WaManifest
// part, its pointers filled in as Task 14 does) that points at their nodes. Used by the derivation tests. Synthetic only.
import type { WaManifest } from '../recorded/whatsapp/wa-manifest';
import { synChat, synChatList, synContactInfo, synId, synNotOnWhatsApp, synSpec, synXml } from './wa-synthetic';

export const SYN_FIX_PKG = 'com.whatsapp.w4b' as const;
const PKG = SYN_FIX_PKG;
export const SYN_FIX_RUN = '0a1b2c3d';
/** The synthetic run's tokens by step label (catalogue-wa.ts numbers the real ones in catalogue order). */
export const SYN_TOKENS = {
  DRAFT: 'JRC-0a1b2c3d-01', IN1: 'JRC-0a1b2c3d-02', OUT1: 'JRC-0a1b2c3d-06', OUT2: 'JRC-0a1b2c3d-07', OUT3: 'JRC-0a1b2c3d-08',
  OUT4: 'JRC-0a1b2c3d-09', CAP: 'JRC-0a1b2c3d-10', LONG: 'JRC-0a1b2c3d-13', GRP: 'JRC-0a1b2c3d-14',
} as const;
const T = SYN_TOKENS;
export const synFixId = (n: string): string => synId(PKG, n);
export const SYN_FIXTURE_FILES = new Map<string, string>([
  ['chat-list.appium.xml', synChatList(PKG, [{ title: 'Xxxx', preview: 'Xxxxxxx', time: '10:00', muted: true }])],
  ['chat-draft.appium.xml', synChat(PKG, { title: 'Xxxx', days: [], compose: T.DRAFT })],
  ['chat-inbound.appium.xml', synChat(PKG, { title: 'Xxxx', days: [{ label: 'TODAY', bubbles: [{ direction: 'INBOUND', text: T.IN1, time: '00:00' }] }] })],
  ['chat-ticks.appium.xml', synChat(PKG, { title: 'Xxxx', days: [{ label: 'YESTERDAY', bubbles: [
    { direction: 'OUTBOUND', text: T.OUT1, time: '00:00', status: 'Syn pending' },
    { direction: 'OUTBOUND', text: T.OUT2, time: '00:00', status: 'Syn sent' },
    { direction: 'OUTBOUND', text: T.OUT3, time: '00:00', status: 'Syn delivered' },
    { direction: 'OUTBOUND', text: T.OUT4, time: '00:00', status: 'Syn read' },
  ] }] })],
  ['chat-media.appium.xml', synChat(PKG, { title: 'Xxxx', days: [{ label: 'TODAY', bubbles: [
    { direction: 'INBOUND', text: '', time: '00:00', media: 'image', caption: T.CAP },
    { direction: 'INBOUND', text: '', time: '00:00', media: 'voice' },
    { direction: 'INBOUND', text: 'Syn message deleted', time: '00:00' },
    { direction: 'INBOUND', text: T.LONG, time: '00:00', readMore: true },
  ] }] })],
  ['chat-group.appium.xml', synChat(PKG, { title: 'Xxxx', days: [{ label: 'TODAY', bubbles: [{ direction: 'INBOUND', text: T.GRP, time: '00:00', sender: 'Xxx' }] }] })],
  ['contact-info.appium.xml', synContactInfo(PKG, { name: 'Xxxx', number: '+90 500 000 00 02', about: 'Xxxxx' })],
  ['not-on-whatsapp.appium.xml', synNotOnWhatsApp(PKG)],
  ['settings.appium.xml', synXml(PKG, [{ id: synFixId('settings_root'), text: 'Settings' }])],
]);
// the synthetic builder writes one format; the raw-adb copy of each screen is the same XML
for (const [name, text] of [...SYN_FIXTURE_FILES]) SYN_FIXTURE_FILES.set(name.replace('.appium.xml', '.uiautomator.xml'), text);
const screen = (name: string) => ({ appium: `${name}.appium.xml`, uiautomator: `${name}.uiautomator.xml` });
const SPEC = synSpec(PKG);

export function synManifest(over: Partial<NonNullable<WaManifest['roles']>> = {}): WaManifest {
  return {
    schema: 1, packageName: PKG, versionName: '9.9.9-syn', role: 'BUSINESS', userId: 0, recordedOn: '2026-10-03',
    device: { model: 'Synthetic', androidVersion: '14' }, runId: SYN_FIX_RUN,
    approvedLabels: ['Read more', 'Settings', 'Syn delivered', 'Syn message deleted', 'Syn number is not on WhatsApp', 'Syn pending', 'Syn read', 'Syn send', 'Syn sent', 'TODAY', 'YESTERDAY'],
    tokens: { ...SYN_TOKENS }, identities: { self: '+905000000001', counterpart: '+905000000002' },
    screens: Object.fromEntries(['chat-list', 'chat-draft', 'chat-inbound', 'chat-ticks', 'chat-media', 'chat-group', 'contact-info', 'not-on-whatsapp', 'settings'].map((n) => [n, screen(n)])),
    notifications: {}, unrecorded: [],
    roles: {
      chatList: { screen: 'chat-list', resourceId: synFixId('chat_list') }, chatListRow: { screen: 'chat-list', resourceId: synFixId('list_row') },
      chatListRowTitle: { screen: 'chat-list', resourceId: synFixId('list_title') }, chatListRowPreview: { screen: 'chat-list', resourceId: synFixId('list_preview') },
      chatListRowTime: { screen: 'chat-list', resourceId: synFixId('list_time') }, chatListRowMuted: { screen: 'chat-list', resourceId: synFixId('list_muted') },
      compose: { screen: 'chat-draft', textContains: T.DRAFT }, send: { screen: 'chat-draft', resourceId: synFixId('send') },
      messageList: { screen: 'chat-inbound', resourceId: synFixId('messages') }, chatTitle: { screen: 'chat-inbound', resourceId: synFixId('title') }, chatPane: null,
      bubbleRows: [{ screen: 'chat-inbound', resourceId: synFixId('row') }], bubbleText: { screen: 'chat-inbound', textContains: T.IN1 },
      bubbleTime: { screen: 'chat-inbound', resourceId: synFixId('time') }, bubbleStatus: { screen: 'chat-ticks', resourceId: synFixId('status') },
      daySeparator: { screen: 'chat-inbound', resourceId: synFixId('day') }, caption: { screen: 'chat-media', textContains: T.CAP },
      groupMarker: { screen: 'chat-group', resourceId: synFixId('sender') }, readMore: { screen: 'chat-media', resourceId: synFixId('read_more') },
      media: { image: { screen: 'chat-media', resourceId: synFixId('image') }, 'voice-note': { screen: 'chat-media', resourceId: synFixId('voice') } },
      contactInfo: { screen: 'contact-info', resourceId: synFixId('info_root') }, contactInfoNumber: { screen: 'contact-info', textContains: '+90 500 000 00 02' },
      sensitive: [{ screen: 'settings', resourceId: synFixId('settings_root') }],
      customerText: [
        { screen: 'chat-inbound', resourceId: synFixId('title') }, { screen: 'contact-info', resourceId: synFixId('info_name') },
        { screen: 'contact-info', resourceId: synFixId('info_about') }, { screen: 'chat-list', resourceId: synFixId('list_title') },
      ],
      ...over,
    },
    literals: {
      delivery: {
        clock: { at: { screen: 'chat-ticks', resourceId: synFixId('status'), nth: 0 }, attr: 'content-desc' },
        sent: { at: { screen: 'chat-ticks', resourceId: synFixId('status'), nth: 1 }, attr: 'content-desc' },
        delivered: { at: { screen: 'chat-ticks', resourceId: synFixId('status'), nth: 2 }, attr: 'content-desc' },
        read: { at: { screen: 'chat-ticks', resourceId: synFixId('status'), nth: 3 }, attr: 'content-desc' },
      },
      today: [{ at: { screen: 'chat-inbound', resourceId: synFixId('day') } }], yesterday: [{ at: { screen: 'chat-ticks', resourceId: synFixId('day') } }],
      deleted: [{ at: { screen: 'chat-media', textContains: 'Syn message deleted' } }], edited: [],
      readMore: [{ at: { screen: 'chat-media', resourceId: synFixId('read_more') } }],
      notOnWhatsApp: [{ at: { screen: 'not-on-whatsapp', resourceId: synFixId('dialog_message') }, part: 'Syn number is not on WhatsApp' }],
      restriction: [],
    },
    notification: { ...SPEC.notifications, ignoreChannelIds: [...SPEC.notifications.ignoreChannelIds], callChannelIds: [...SPEC.notifications.callChannelIds],
      media: SPEC.notifications.media.map((x) => ({ ...x, placeholders: [...x.placeholders] })), deletedTexts: [...SPEC.notifications.deletedTexts],
      reactionPrefixes: [...SPEC.notifications.reactionPrefixes], editPrefixes: [...SPEC.notifications.editPrefixes] },
    numericDateOrder: 'MDY',
  };
}
```

`v2/services/phone/test/recorded/whatsapp/derive-wa-spec.spec.ts`:

```ts
// v2/services/phone/test/recorded/whatsapp/derive-wa-spec.spec.ts — derivation from a SYNTHETIC WhatsApp recording (the
// real one is recorded on the owner's phone, plan 13 Task 13). Synthetic data only (spec §10.6).
import { mkdtempSync, rmSync, writeFileSync, mkdirSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { parseWaThread } from '../../../src/domain/apps/whatsapp/wa-screens';
import { waSpecProblems } from '../../../src/domain/apps/whatsapp/wa-spec';
import { SYN_FIX_PKG, SYN_FIXTURE_FILES, SYN_TOKENS, synFixId, synManifest } from '../../support/wa-syn-fixtures';
import { renderSelectorsModule } from '../render-data';
import { isMaskedValue, isStableLiteral, RESERVED_NUMBER_RE } from './derive-chain';
import { DeriveError, deriveWaSpec } from './derive-wa-spec';
import { renderWaSpecModule, WA_GENERATED } from './render-wa';
import { waFiles, waRecordingsOf, type WaManifest } from './wa-manifest';

const id = synFixId;
const files = SYN_FIXTURE_FILES;
const manifest = synManifest;

describe('deriveWaSpec (spec §7.5: selectors are data, read from recordings)', () => {
  it('derives a usable spec whose ids and literals all come from the recorded nodes', () => {
    const { spec, sendButton } = deriveWaSpec(manifest(), files);
    expect(waSpecProblems(spec)).toEqual([]);
    expect(spec.selectors.composeField).toEqual([{ strategy: 'resource-id', value: id('compose') }, { strategy: 'structural', value: '0/2' }]);
    expect(sendButton).toEqual([{ strategy: 'resource-id', value: id('send') }, { strategy: 'content-desc', value: 'Syn send' }, { strategy: 'structural', value: '0/3' }]);
    expect(spec.screens.map((s) => [s.screenClass, s.frameResourceIds])).toEqual([
      ['SETTINGS_SENSITIVE', [id('settings_root')]], ['CONTACT_INFO', [id('info_root')]], ['CHAT', [id('compose')]], ['CHAT_LIST', [id('chat_list')]],
    ]);
    expect(spec.messageListContainerIds).toEqual([id('chat_list'), id('header'), id('info_card'), id('list_row'), id('messages')].sort());
    expect(spec.delivery).toEqual({ clock: ['Syn pending'], sent: ['Syn sent'], delivered: ['Syn delivered'], read: ['Syn read'], failed: [] });
    expect(spec.dates).toEqual({ today: ['TODAY'], yesterday: ['YESTERDAY'], numericOrder: 'MDY' });
    expect(spec.notOnWhatsAppTexts).toEqual(['Syn number is not on WhatsApp']);
    expect(spec.thread).toMatchObject({ textIds: [id('text')], captionIds: [id('caption')], statusIds: [id('status')], groupMarkerIds: [id('sender')], readMoreIds: [id('read_more')], readMoreTexts: ['Read more'], deletedTexts: ['Syn message deleted'] });
    expect(spec.contactInfoNumberIds).toEqual([id('info_number')]);
    // the derived spec parses the recordings it came from
    const q = parseWaThread(files.get('chat-ticks.appium.xml') ?? '', spec, '2026-10-07');
    expect(q?.bubbles.map((b) => [b.day, b.delivery])).toEqual([['2026-10-06', 'clock'], ['2026-10-06', 'sent'], ['2026-10-06', 'delivered'], ['2026-10-06', 'read']]);
  });

  it('refuses a manifest whose pointers are not filled in, a locator that finds nothing, a masked literal, and a screen-rule node inside a customer-text container', () => {
    expect(() => deriveWaSpec({ ...manifest(), roles: null }, files)).toThrow(/not filled in yet/);
    expect(() => deriveWaSpec(manifest({ compose: { screen: 'chat-draft', textContains: 'JRC-0a1b2c3d-99' } }), files)).toThrow(DeriveError);
    const masked = manifest();
    if (masked.literals === null) throw new Error('synthetic manifest has literals');
    const bad: WaManifest = { ...masked, literals: { ...masked.literals, delivery: { read: { at: { screen: 'chat-inbound', resourceId: id('title') } } } } };
    expect(() => deriveWaSpec(bad, files)).toThrow(/not a kept interface text/);
    expect(() => deriveWaSpec(manifest({ sensitive: [{ screen: 'chat-inbound', resourceId: id('title') }] }), files)).toThrow(/inside a customer-text container/);
  });

  it('never takes a masked text, a token, a reserved number or a time for a literal', () => {
    for (const v of ['Xxxx Xxxxx', '00:00', SYN_TOKENS.IN1, '+90 500 000 00 02', '10:45 PM', '']) expect(isStableLiteral(v)).toBe(false);
    for (const v of ['Send', "isn't on WhatsApp.", 'Read more']) expect(isStableLiteral(v)).toBe(true);
    expect(isMaskedValue('Xxx *00')).toBe(true);
    expect(RESERVED_NUMBER_RE.test('905000000002@s.example.invalid')).toBe(true);
  });
});

describe('the generated modules of a WhatsApp package', () => {
  it('the spec module exports the spec under the package\'s name and holds no Send selector; selectors.ts holds the chain', () => {
    const { spec, sendButton } = deriveWaSpec(manifest(), files);
    const names = WA_GENERATED[SYN_FIX_PKG];
    const text = renderWaSpecModule(spec, names);
    expect(text).toContain('export const W4B_DRIVER_SPEC: WhatsAppDriverSpec = {');
    expect(text).not.toMatch(/SEND_BUTTON/);
    const sel = renderSelectorsModule(spec.packageName, spec.versionName, sendButton, names);
    expect(sel).toContain("export const W4B_PACKAGE = 'com.whatsapp.w4b';");
    expect(sel).toContain('export const SEND_BUTTON_W4B: UiSelectorChain = [');
  });

  it('a recording directory loads through plan 12\'s loader with the WhatsApp schema (RECORDED_FIXTURES_ROOT layout)', () => {
    const root = mkdtempSync(join(tmpdir(), 'wa-rec-'));
    try {
      const dir = join(root, SYN_FIX_PKG, '9.9.9-syn');
      mkdirSync(dir, { recursive: true });
      for (const [name, text] of files) writeFileSync(join(dir, name), text);
      writeFileSync(join(dir, 'manifest.json'), JSON.stringify(manifest()));
      const [rec] = waRecordingsOf(SYN_FIX_PKG, root);
      if (rec === undefined) throw new Error('no recording loaded');
      expect(deriveWaSpec(rec.manifest, waFiles(rec)).spec).toEqual(deriveWaSpec(manifest(), files).spec);
      writeFileSync(join(dir, 'manifest.json'), JSON.stringify({ ...manifest(), marker: 'stray' }));
      expect(() => waRecordingsOf(SYN_FIX_PKG, root)).toThrow(/marker/);           // strict: a field the recorder did not write fails
    } finally {
      rmSync(root, { recursive: true, force: true });
    }
  });
});
```

- [ ] **Step 2: Run them and see them fail**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs test/recorded/whatsapp`
Expected: FAIL with `Cannot find module '../recorded/whatsapp/wa-manifest' from 'test/support/wa-syn-fixtures.ts'`.

- [ ] **Step 3: Implement**

`v2/services/phone/test/recorded/manifest.ts` (plan 12 Task 13) — four edits, each before → after:

1. After the line `export type RecordedCapture = RecordingManifest['captures'][number];` — replace

```ts
export type RecordedCapture = RecordingManifest['captures'][number];
```

   with

```ts
export type RecordedCapture = RecordingManifest['captures'][number];
/** The header fields every recording's manifest carries (C12-3; plan 13's WhatsApp manifest too, D323). */
export type RecordingHeader = Pick<RecordingManifest, 'schema' | 'versionName' | 'role' | 'userId' | 'recordedOn' | 'device' | 'runId' | 'approvedLabels'>;
```

2. Replace

```ts
/** A recording as derivation reads it: its manifest and its files (on disk, or in memory for the synthetic one). */
export interface Recording { dir: string; manifest: RecordingManifest; read(file: string): string }
```

   with

```ts
/** A recording as derivation reads it: its manifest and its files (on disk, or in memory for the synthetic one). The
 *  manifest type is a parameter: plan 13's WhatsApp recordings carry the same header with their own part (D323). */
export interface RecordingOf<M> { dir: string; manifest: M; read(file: string): string }
export type Recording = RecordingOf<RecordingManifest>;
```

3. Replace `loadRecording`

```ts
export function loadRecording(dir: string): Recording {
  const manifest = RecordingManifestSchema.parse(JSON.parse(readFileSync(join(dir, 'manifest.json'), 'utf8')));
  return { dir, manifest, read: (file) => readFileSync(join(dir, file), 'utf8') };
}
```

   with

```ts
/** A recording directory, its manifest.json parsed by `schema` (default: the Instagram manifest; plan 13 passes
 *  WaRecordingManifestSchema). */
export function loadRecording(dir: string): Recording;
export function loadRecording<M>(dir: string, schema: z.ZodType<M>): RecordingOf<M>;
export function loadRecording(dir: string, schema: z.ZodType<unknown> = RecordingManifestSchema): RecordingOf<unknown> {
  const manifest = schema.parse(JSON.parse(readFileSync(join(dir, 'manifest.json'), 'utf8')));
  return { dir, manifest, read: (file) => readFileSync(join(dir, file), 'utf8') };
}
```

4. Replace the head of `recordingsOf` (its `.sort(…)` line stays)

```ts
/** Every recorded version of a package (test/fixtures/<package>/<version>/manifest.json), oldest recording first. */
export function recordingsOf(packageName: string, root = FIXTURES_ROOT): Recording[] {
  const base = join(root, packageName);
  if (!existsSync(base)) return [];
  return readdirSync(base).filter((v) => existsSync(join(base, v, 'manifest.json'))).map((v) => loadRecording(join(base, v)))
```

   with

```ts
/** Every recorded version of a package (test/fixtures/<package>/<version>/manifest.json), oldest recording first. */
export function recordingsOf(packageName: string, root?: string): Recording[];
export function recordingsOf<M extends RecordingHeader>(packageName: string, root: string, schema: z.ZodType<M>): Array<RecordingOf<M>>;
export function recordingsOf(packageName: string, root = FIXTURES_ROOT, schema: z.ZodType<RecordingHeader> = RecordingManifestSchema): Array<RecordingOf<RecordingHeader>> {
  const base = join(root, packageName);
  if (!existsSync(base)) return [];
  return readdirSync(base).filter((v) => existsSync(join(base, v, 'manifest.json'))).map((v) => loadRecording(join(base, v), schema))
```

Plan 12's callers (`loadRecording(dir)`, `recordingsOf(pkg)`, `recordingsOf(pkg, root)`) keep their types: the
one-argument overloads still return `Recording`.

`v2/services/phone/test/recorded/whatsapp/wa-manifest.ts`:

```ts
// v2/services/phone/test/recorded/whatsapp/wa-manifest.ts — manifest.json of a WhatsApp recording (plan 13; contracts
// §6.5(b), D323), parsed strictly: plan 12's header fields with a WhatsApp package, then the WaManifest part
// (v2/experiments/phone/src/rec/manifest-wa.ts writes it; the two stay field-for-field equal). The recorder leaves
// `roles`, `literals`, `notification` and `numericDateOrder` null; the executor fills them in from the sanitised files
// (plan 13 Task 14): they only POINT at recorded nodes, every id and literal is read from the node (derive-wa-spec.ts).
// Test code: run by the generator, never by the service.
import { MEDIA_KINDS } from '@jeeta/contracts';
import { z } from 'zod';
import { FIXTURES_ROOT, loadRecording, recordingsOf, type RecordingOf } from '../manifest';

const SCREEN = z.string().regex(/^[a-z0-9][a-z0-9-]{0,39}$/);
/** Where a role's node is on a recorded screen. */
export const LocatorSchema = z.union([
  z.strictObject({ screen: SCREEN, resourceId: z.string().min(1), nth: z.number().int().min(0).optional() }),
  z.strictObject({ screen: SCREEN, textContains: z.string().min(1) }),
  z.strictObject({ screen: SCREEN, contentDesc: z.string().min(1) }),
  z.strictObject({ screen: SCREEN, path: z.string().regex(/^\d+(?:\/\d+)*$/) }),
]);
export type Locator = z.infer<typeof LocatorSchema>;
/** A literal on a recorded node: its text (default) or content-desc, or the stated part of it. */
export const LiteralRefSchema = z.strictObject({ at: LocatorSchema, attr: z.enum(['text', 'content-desc']).optional(), part: z.string().min(1).optional() });
export type LiteralRef = z.infer<typeof LiteralRefSchema>;

const ROLES = z.strictObject({
  chatList: LocatorSchema, chatListRow: LocatorSchema, chatListRowTitle: LocatorSchema, chatListRowPreview: LocatorSchema,
  chatListRowTime: LocatorSchema, chatListRowMuted: LocatorSchema.nullable(),
  compose: LocatorSchema, send: LocatorSchema, messageList: LocatorSchema, chatTitle: LocatorSchema, chatPane: LocatorSchema.nullable(),
  bubbleRows: z.array(LocatorSchema).min(1), bubbleText: LocatorSchema, bubbleTime: LocatorSchema, bubbleStatus: LocatorSchema,
  daySeparator: LocatorSchema, caption: LocatorSchema.nullable(), groupMarker: LocatorSchema.nullable(), readMore: LocatorSchema.nullable(),
  media: z.partialRecord(z.enum(MEDIA_KINDS), LocatorSchema),
  contactInfo: LocatorSchema, contactInfoNumber: LocatorSchema.nullable(),
  /** Settings, linked devices, account: no automated tap ever (spec §7.5). */
  sensitive: z.array(LocatorSchema),
  /** Every recorded node that shows customer-controlled text (titles, previews, bubbles, contact name, about). */
  customerText: z.array(LocatorSchema),
});
const LITERALS = z.strictObject({
  delivery: z.partialRecord(z.enum(['clock', 'sent', 'delivered', 'read', 'failed']), LiteralRefSchema),
  today: z.array(LiteralRefSchema), yesterday: z.array(LiteralRefSchema),
  deleted: z.array(LiteralRefSchema), edited: z.array(LiteralRefSchema), readMore: z.array(LiteralRefSchema),
  notOnWhatsApp: z.array(LiteralRefSchema), restriction: z.array(LiteralRefSchema),
});
/** Filled from the sanitised notification files (and experiment 2); the fixture test proves it against them. */
const NOTIFICATION = z.strictObject({
  keyField: z.enum(['shortcut', 'tag', 'key', 'none']), numberPattern: z.string().nullable(),
  groupFlag: z.enum(['isGroupConversation', 'not-marked']), groupKeyPattern: z.string().nullable(),
  ignoreChannelIds: z.array(z.string()), callChannelIds: z.array(z.string()),
  media: z.array(z.strictObject({ kind: z.enum(MEDIA_KINDS), prefix: z.string(), placeholders: z.array(z.string()) })),
  deletedTexts: z.array(z.string()), reactionPrefixes: z.array(z.string()), editPrefixes: z.array(z.string()),
});

export const WaRecordingManifestSchema = z.strictObject({
  schema: z.literal(1),
  packageName: z.enum(['com.whatsapp.w4b', 'com.whatsapp']),
  versionName: z.string().regex(/^[A-Za-z0-9._-]{1,40}$/),
  role: z.enum(['BUSINESS', 'PROBE']),
  userId: z.literal(0),
  recordedOn: z.string().regex(/^\d{4}-\d{2}-\d{2}$/),
  device: z.strictObject({ model: z.string(), androidVersion: z.string() }),
  runId: z.string().regex(/^[0-9a-f]{8}$/),
  approvedLabels: z.array(z.string()),
  /** Step label (DRAFT, IN1, …) → the token typed in that step. */
  tokens: z.record(z.string().regex(/^[A-Z0-9]{2,8}$/), z.string().regex(/^JRC-[0-9a-f]{8}-\d{2}$/)),
  /** The run's two accounts as the fixtures show them (reserved slots 01 and 02). */
  identities: z.strictObject({ self: z.string().regex(/^\+\d{8,15}$/), counterpart: z.string().regex(/^\+\d{8,15}$/) }),
  screens: z.record(SCREEN, z.strictObject({ appium: z.string(), uiautomator: z.string() })),
  notifications: z.record(z.string(), z.string().regex(/^notif-[a-z0-9-]+\.txt$/)),
  unrecorded: z.array(z.strictObject({ step: z.string(), reason: z.string() })),
  roles: ROLES.nullable(),
  literals: LITERALS.nullable(),
  notification: NOTIFICATION.nullable(),
  numericDateOrder: z.enum(['MDY', 'DMY']).nullable(),
  /** A customer-text container to add when a customer text's nearest id ancestor is not the right one. */
  extraContainerIds: z.array(z.string()).optional(),
});
export type WaManifest = z.infer<typeof WaRecordingManifestSchema>;
export type WaRecording = RecordingOf<WaManifest>;

/** The business app and the probe app of the WhatsApp channel (spec §7.5 "Prob hesapları"). */
export const WA_RECORDED_PACKAGES = ['com.whatsapp.w4b', 'com.whatsapp'] as const;

export const loadWaRecording = (dir: string): WaRecording => loadRecording(dir, WaRecordingManifestSchema);
/** Every recorded version of a WhatsApp package under test/fixtures (RECORDED_FIXTURES_ROOT honoured), oldest first. */
export const waRecordingsOf = (packageName: string, root: string = FIXTURES_ROOT): WaRecording[] => recordingsOf(packageName, root, WaRecordingManifestSchema);

/** The fixture files a recording's manifest names, read into a map (file name → text). */
export function waFiles(rec: WaRecording): Map<string, string> {
  const names = [...Object.values(rec.manifest.screens).flatMap((s) => [s.appium, s.uiautomator]), ...Object.values(rec.manifest.notifications)];
  return new Map(names.map((n) => [n, rec.read(n)] as const));
}
```

`v2/services/phone/test/recorded/whatsapp/derive-chain.ts`:

```ts
// v2/services/phone/test/recorded/whatsapp/derive-chain.ts — a selector chain derived from a RECORDED node, never typed
// by hand (spec §7.5 "seçici zincirleri (kaynak kimliği → içerik açıklaması → metin → yapısal/geometrik)"). Only
// selectors that are unique on the recorded screen enter the chain (resolveChain treats two matches as AMBIGUOUS, never
// a guess); masked values, the run's tokens, reserved numbers and date/time labels never do (they change from screen to
// screen). Test code (D323): it imports nothing from v2/experiments/ — it knows the sanitiser's output only by its shape.
import type { UiSelector, UiSelectorChain } from '@jeeta/contracts';
import { flattenTree, matchesSelector, nodeAtPath, type UiNode, type UiTree } from '../../../src/domain/ui/ui-dump';
import type { Locator } from './wa-manifest';

/** The run's tokens (JRC-<run id>-<nn>) as the recorder typed them. */
export const TOKEN_RE = /JRC-[0-9a-f]{8}-\d{2}/g;
/** A reserved number (D249) in any of the shapes the sanitiser writes: +90 500 000 00 00–99 (with or without 90/0 and
 *  separators) and +44 7700 900000–900999. */
export const RESERVED_NUMBER_RE = /(?<!\d)(?:\+?(?:00)?90[\s().-]*)?0?[\s().-]*500[\s().-]*000[\s().-]*00[\s().-]*\d{2}(?!\d)|(?<!\d)(?:\+?(?:00)?44[\s().-]*)?7700[\s().-]*900[\s().-]*\d{3}(?!\d)/;

const MONTHS = ['january', 'february', 'march', 'april', 'may', 'june', 'july', 'august', 'september', 'october', 'november', 'december'];
const WEEKDAYS = ['monday', 'tuesday', 'wednesday', 'thursday', 'friday', 'saturday', 'sunday'];
const DATE_WORDS = new Set<string>([
  'am', 'pm', 'today', 'yesterday', 'sept',
  ...MONTHS, ...MONTHS.map((m) => m.slice(0, 3)), ...WEEKDAYS, ...WEEKDAYS.map((d) => d.slice(0, 3)),
]);

/** A date or time label ("10:45", "10:45 PM", "TODAY", "September 24, 2026", "9/24/26", "Monday"): only date words,
 *  numbers of at most four digits and the separators , . / : - and spaces; at most 40 characters. */
export function isDateTimeLabel(value: string): boolean {
  if (value.length === 0 || value.length > 40) return false;
  const tokens = value.split(/[\s,./:\-  ]+/u).filter((t) => t.length > 0);
  if (tokens.length === 0) return false;
  return tokens.every((t) => /^\d{1,4}$/.test(t) || DATE_WORDS.has(t.toLowerCase()));
}

/** A value the sanitiser masked (letters → x/X, digits → 0, other symbols → *), tokens and reserved numbers aside —
 *  never a usable selector or literal. */
export function isMaskedValue(value: string): boolean {
  const rest = value.replace(TOKEN_RE, '').replace(new RegExp(RESERVED_NUMBER_RE.source, 'g'), '');
  return /[\p{L}\p{N}]/u.test(rest) && !/[^\P{L}xX]/u.test(rest) && !/[1-9]/.test(rest);
}

/** A value that is the same on every screen of this app version: no masking, token, reserved number or date. */
export function isStableLiteral(value: string): boolean {
  if (value === '' || isMaskedValue(value) || isDateTimeLabel(value) || RESERVED_NUMBER_RE.test(value)) return false;
  return !new RegExp(TOKEN_RE.source).test(value);
}

export function deriveChain(tree: UiTree, node: UiNode): UiSelectorChain {
  const nodes = flattenTree(tree);
  const unique = (s: UiSelector): boolean => nodes.filter((n) => matchesSelector(n, s)).length === 1;
  const chain: UiSelector[] = [];
  const add = (s: UiSelector): void => { if (unique(s)) chain.push(s); };
  if (node.resourceId !== '') add({ strategy: 'resource-id', value: node.resourceId });
  if (isStableLiteral(node.contentDesc)) add({ strategy: 'content-desc', value: node.contentDesc });
  if (isStableLiteral(node.text)) add({ strategy: 'text', value: node.text });
  chain.push({ strategy: 'structural', value: node.path });
  return chain;
}

export class LocatorError extends Error {}

/** The node a locator names on its screen's tree; throws LocatorError (with the role) when there is none or, for a
 *  text or content-desc locator, more than one. */
export function locate(trees: ReadonlyMap<string, UiTree>, role: string, loc: Locator): UiNode {
  const tree = trees.get(loc.screen);
  if (tree === undefined) throw new LocatorError(`${role}: screen "${loc.screen}" is not in the manifest`);
  const all = flattenTree(tree);
  let hits: UiNode[];
  if ('path' in loc) { const n = nodeAtPath(tree, loc.path); hits = n === null ? [] : [n]; }
  else if ('resourceId' in loc) { const n = all.filter((x) => x.resourceId === loc.resourceId)[loc.nth ?? 0]; hits = n === undefined ? [] : [n]; }
  else if ('textContains' in loc) hits = all.filter((x) => x.text.includes(loc.textContains));
  else hits = all.filter((x) => x.contentDesc === loc.contentDesc);
  if (hits.length !== 1 || hits[0] === undefined) throw new LocatorError(`${role}: ${hits.length} nodes match ${JSON.stringify(loc)}`);
  return hits[0];
}

/** The nearest ancestor of `node` that carries a resource id (the container to exclude a customer text with). */
export function nearestIdAncestor(tree: UiTree, node: UiNode): UiNode | null {
  const parts = node.path.split('/');
  for (let i = parts.length - 1; i >= 1; i--) {
    const anc = nodeAtPath(tree, parts.slice(0, i).join('/'));
    if (anc !== null && anc.resourceId !== '') return anc;
  }
  return null;
}
```

`v2/services/phone/test/recorded/whatsapp/derive-wa-spec.ts`:

```ts
// v2/services/phone/test/recorded/whatsapp/derive-wa-spec.ts — a WhatsAppDriverSpec DERIVED from a WhatsApp recording
// (sanitised dumps + the manifest's pointers to where each role sits). Every id and literal is read from a recorded node;
// the manifest only points at nodes. Spec §7.5 "Seçiciler veri olarak tutulur", §14 "Sıralama notları" ("henüz
// görülmemiş bir ekranın seçicisini plana yazmak uydurmak olurdu"). Test code (D323): plan 12's generator
// (generate-driver-data.spec.ts) runs it and writes the generated modules; the service never imports it.
import type { UiSelectorChain } from '@jeeta/contracts';
import type { DialogRule, ScreenRule } from '../../../src/domain/apps/driver-data';
import type { BubbleDelivery } from '../../../src/domain/apps/thread-queue';
import { WA_DOCUMENTED_RESTRICTION_TEXTS, type WaMediaKind, type WhatsAppDriverSpec } from '../../../src/domain/apps/whatsapp/wa-spec';
import { insideAny, parseUiDump, type UiNode, type UiTree } from '../../../src/domain/ui/ui-dump';
import { deriveChain, isMaskedValue, isStableLiteral, locate, LocatorError, nearestIdAncestor } from './derive-chain';
import type { LiteralRef, Locator, WaManifest } from './wa-manifest';

/** AOSP SystemUI's USB-debugging prompt (`usb_debugging_title`, "Allow USB debugging?") — a security dialog: P1 at
 *  once, nothing touched (spec §7.5). From the AOSP source, UNVERIFIED on the owner's phone until it is recorded. */
export const ANDROID_SECURITY_DIALOGS: readonly DialogRule[] = [
  { id: 'USB_DEBUG_OTHER_KEY', kind: 'SECURITY', match: { packages: ['com.android.systemui'], frameResourceIds: [], frameTexts: ['Allow USB debugging?'] }, actions: [] },
];

export class DeriveError extends Error {}

export interface DerivedWaDriver { spec: WhatsAppDriverSpec; sendButton: UiSelectorChain }

/** Derives the spec and the Send chain. `files` maps a fixture file name to its text. Throws DeriveError naming the
 *  role when the manifest's pointers are not filled in, a locator finds nothing, a node has no resource id where one is
 *  needed, or a literal is masked (the operator did not approve it during the recording). */
export function deriveWaSpec(m: WaManifest, files: ReadonlyMap<string, string>): DerivedWaDriver {
  const r = m.roles;
  const lits = m.literals;
  if (r === null || lits === null || m.notification === null) {
    throw new DeriveError(`${m.packageName} ${m.versionName}: manifest.json roles, literals and notification are not filled in yet (plan 13 Task 14 Step 3)`);
  }
  const trees = new Map<string, UiTree>();
  for (const [name, f] of Object.entries(m.screens)) {
    const text = files.get(f.appium);
    const tree = text === undefined ? null : parseUiDump(text);
    if (tree === null) throw new DeriveError(`screen ${name}: ${f.appium} is missing or not a dump`);
    trees.set(name, tree);
  }
  const at = (role: string, loc: Locator): UiNode => {
    try { return locate(trees, role, loc); } catch (e) { throw new DeriveError(e instanceof LocatorError ? e.message : String(e)); }
  };
  const treeOf = (loc: Locator): UiTree => trees.get(loc.screen) as UiTree;
  const rid = (role: string, loc: Locator): string => {
    const n = at(role, loc);
    if (n.resourceId === '') throw new DeriveError(`${role}: the recorded node has no resource id`);
    return n.resourceId;
  };
  const ridOpt = (role: string, loc: Locator | null): string[] => (loc === null ? [] : [rid(role, loc)]);
  const chain = (role: string, loc: Locator): UiSelectorChain => deriveChain(treeOf(loc), at(role, loc));
  /** A day word ("TODAY") is a date label by nature; every other literal must be a stable interface text. */
  const literal = (role: string, ref: LiteralRef, dayWord = false): string => {
    const n = at(role, ref.at);
    const value = (ref.attr ?? 'text') === 'text' ? n.text : n.contentDesc;
    const lit = ref.part ?? value;
    const stable = dayWord ? lit !== '' && !isMaskedValue(lit) : isStableLiteral(lit);
    if (!value.includes(lit) || !stable) throw new DeriveError(`${role}: "${lit}" is not a kept interface text of the recorded node (approve it during the recording and record again)`);
    return lit;
  };
  const literals = (role: string, refs: readonly LiteralRef[], dayWord = false): string[] => [...new Set(refs.map((x) => literal(role, x, dayWord)))];

  const containers = new Set<string>([rid('chatList', r.chatList), rid('messageList', r.messageList), ...(m.extraContainerIds ?? [])]);
  for (const [i, loc] of r.customerText.entries()) {
    const anc = nearestIdAncestor(treeOf(loc), at(`customerText[${i}]`, loc));
    if (anc === null) throw new DeriveError(`customerText[${i}]: no ancestor with a resource id (add one to extraContainerIds)`);
    containers.add(anc.resourceId);
  }
  const ruleNodes: Array<[string, Locator]> = [['compose', r.compose], ['chatList', r.chatList], ['contactInfo', r.contactInfo], ...r.sensitive.map((l, i): [string, Locator] => [`sensitive[${i}]`, l])];
  for (const [role, loc] of ruleNodes) {
    if (insideAny(treeOf(loc), at(role, loc), [...containers])) {
      throw new DeriveError(`${role}: a screen-rule node lies inside a customer-text container; name a narrower container in extraContainerIds`);
    }
  }

  const screens: ScreenRule[] = [
    ...r.sensitive.map((l, i): ScreenRule => ({ screenClass: 'SETTINGS_SENSITIVE', frameResourceIds: [rid(`sensitive[${i}]`, l)], frameTexts: [] })),
    { screenClass: 'CONTACT_INFO', frameResourceIds: [rid('contactInfo', r.contactInfo)], frameTexts: [] },
    { screenClass: 'CHAT', frameResourceIds: [rid('compose', r.compose)], frameTexts: [] },
    { screenClass: 'CHAT_LIST', frameResourceIds: [rid('chatList', r.chatList)], frameTexts: [] },
  ];
  const readMoreNode = r.readMore === null ? null : at('readMore', r.readMore);
  const delivery = (d: BubbleDelivery): string[] => { const ref = lits.delivery[d]; return ref === undefined ? [] : [literal(`delivery.${d}`, ref)]; };
  const spec: WhatsAppDriverSpec = {
    packageName: m.packageName,
    versionName: m.versionName,
    selectors: { composeField: chain('compose', r.compose), messageList: chain('messageList', r.messageList), chatTitle: chain('chatTitle', r.chatTitle) },
    screens,
    dialogs: ANDROID_SECURITY_DIALOGS,
    restrictionTexts: [...new Set([...WA_DOCUMENTED_RESTRICTION_TEXTS, ...literals('restriction', lits.restriction).map((t) => t.toLowerCase())])],
    loggedOutNotificationTexts: [],
    notOnWhatsAppTexts: literals('notOnWhatsApp', lits.notOnWhatsApp),
    messageListContainerIds: [...containers].sort(),
    chatPaneResourceId: r.chatPane === null ? rid('messageList', r.messageList) : rid('chatPane', r.chatPane),
    thread: {
      titleId: rid('chatTitle', r.chatTitle),
      rowIds: [...new Set(r.bubbleRows.map((l, i) => rid(`bubbleRows[${i}]`, l)))],
      textIds: [rid('bubbleText', r.bubbleText)],
      captionIds: ridOpt('caption', r.caption),
      timeIds: [rid('bubbleTime', r.bubbleTime)],
      statusIds: [rid('bubbleStatus', r.bubbleStatus)],
      daySeparatorIds: [rid('daySeparator', r.daySeparator)],
      groupMarkerIds: ridOpt('groupMarker', r.groupMarker),
      readMoreIds: readMoreNode !== null && readMoreNode.resourceId !== '' ? [readMoreNode.resourceId] : [],
      readMoreTexts: literals('readMore', lits.readMore),
      media: (Object.entries(r.media) as Array<[WaMediaKind, Locator]>).map(([kind, l]) => ({ kind, ids: [rid(`media.${kind}`, l)] })),
      deletedTexts: literals('deleted', lits.deleted),
      editedTexts: literals('edited', lits.edited),
    },
    chatList: {
      listId: rid('chatList', r.chatList), rowId: rid('chatListRow', r.chatListRow), titleId: rid('chatListRowTitle', r.chatListRowTitle),
      previewId: rid('chatListRowPreview', r.chatListRowPreview), timeId: rid('chatListRowTime', r.chatListRowTime),
      mutedIds: ridOpt('chatListRowMuted', r.chatListRowMuted),
    },
    contactInfoNumberIds: ridOpt('contactInfoNumber', r.contactInfoNumber),
    delivery: { clock: delivery('clock'), sent: delivery('sent'), delivered: delivery('delivered'), read: delivery('read'), failed: delivery('failed') },
    dates: { today: literals('today', lits.today, true), yesterday: literals('yesterday', lits.yesterday, true), numericOrder: m.numericDateOrder },
    notifications: m.notification,
  };
  return { spec, sendButton: chain('send', r.send) };
}
```

`v2/services/phone/test/recorded/whatsapp/render-wa.ts`:

```ts
// v2/services/phone/test/recorded/whatsapp/render-wa.ts — the source text of a WhatsApp package's generated spec
// module, src/domain/apps/<package>/driver-spec.generated.ts (contracts §6.5(b), D323). Its selectors.ts (the Send chain,
// referenced only by send-tap.ts — spec §13.2 rule 8, plan 01c X10) is plan 12's renderSelectorsModule with these names.
import type { WhatsAppDriverSpec } from '../../../src/domain/apps/whatsapp/wa-spec';
import type { GeneratedNames } from '../render-data';

/** The exported names per WhatsApp package (`dataConst` names the spec). */
export const WA_GENERATED: Readonly<Record<'com.whatsapp.w4b' | 'com.whatsapp', GeneratedNames>> = {
  'com.whatsapp.w4b': { dataConst: 'W4B_DRIVER_SPEC', packageConst: 'W4B_PACKAGE', sendConst: 'SEND_BUTTON_W4B' },
  'com.whatsapp': { dataConst: 'WA_DRIVER_SPEC', packageConst: 'WA_PACKAGE', sendConst: 'SEND_BUTTON_WA' },
};

export function renderWaSpecModule(spec: WhatsAppDriverSpec, names: GeneratedNames): string {
  return `// v2/services/phone/src/domain/apps/${spec.packageName}/driver-spec.generated.ts — GENERATED by\n` +
    `// test/recorded/generate-driver-data.spec.ts from test/fixtures/${spec.packageName}/${spec.versionName}/ (plan 13 Task 14).\n` +
    '// Do not edit: record the app again and regenerate (UPDATE_DRIVER_DATA=1). The Send chain is in selectors.ts.\n' +
    "import type { WhatsAppDriverSpec } from '../whatsapp/wa-spec';\n\n" +
    `export const ${names.dataConst}: WhatsAppDriverSpec = ${JSON.stringify(spec, null, 2)};\n`;
}
```

- [ ] **Step 4: Run them and see them pass**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs test/recorded src/domain/apps/whatsapp && pnpm --filter @jeeta/phone exec tsc -p tsconfig.json --noEmit && pnpm arch:test`
Expected: `derive-wa-spec.spec.ts` `5 passed`; plan 12's `derive.spec.ts` unchanged and green (its one-argument
loader calls); plan 12's generator still green for Instagram (it has no WhatsApp case yet: Task 14 adds it); the
type-check exits 0; the architecture lane passes (no `SEND_BUTTON` outside a `selectors.ts`; no product file under
`src/` imports `test/`).

- [ ] **Step 5: Commit**

Run from the repository root:

```bash
git add v2/services/phone/test/recorded/manifest.ts v2/services/phone/test/recorded/whatsapp v2/services/phone/test/support/wa-syn-fixtures.ts \
  && git commit -m "test(v2-phone): derive a WhatsApp driver spec from a recording, refusing any selector a recording does not show"
```

### Task 9: The WhatsApp `AppFlow` — `wa.me` open, recipient proof, contact-info identity — on a WhatsApp-shaped simulated phone

**Files:**
- Create: `v2/services/phone/src/application/flows/whatsapp/whatsapp.flow.ts`
- Create: `v2/services/phone/test/support/wa-sim.ts`, `v2/services/phone/test/support/wa-flow-rig.ts`
- Modify: `v2/services/phone/src/application/flows/app-flow.ts` (plan 11 Task 19, as plan 12 Task 7 left it; C13-6, D328)
- Test: `v2/services/phone/src/application/flows/whatsapp/whatsapp.flow.spec.ts`

**Interfaces:**
- Consumes: Tasks 3, 6, 7 — `toDriverData`, `WhatsAppDriverSpec`, `WaPackage`, `phoneFromLabel`, `waMeUrl`, `parseWaThread`, `parseWaChatList`, `parseWaContactNumber`, `waHeaderTitle`, `waShowsNotOnWhatsApp`, `classifyWaMessage`, `isWaLoggedOutNotice`, `waCannotReproduce`, `waThreadKeyOf`, `synSpec`, `synId`, `synChat`, `synChatList`, `synContactInfo`, `synNotOnWhatsApp`, `synXml`, `type SynBubble`; plan 11 Task 19 — `interface AppFlow` (C11-3: `packageName`, `data`, `textEntry`, `cannotReproduce`, `threadKeyOf`, `classifyMessage`, `isLoggedOutNotice`, `parseThread`, `parseChatList`, `openForReply`, `openForRead`, `openChatList`, `openListRow`, `readIdentity`, `acceptMessageRequest`), `failure(code, message)`, `type FlowFailure`, `type MessageShape`, `type ReplyTarget`, `type ReadTarget` (plan 12 Task 7 added `lastInboundText?: string | null`; this task adds `expectTexts?: readonly string[]`, C13-6, D328), `createFlowIo`, `type FlowIo` (`openUrl`, `launch`, `screen`, `key`, `tapOn`, `ui`); plan 11 Task 18 — `IngestObservations`, `type ThreadKeyInfo`; plan 11 Task 21 — `FlowRunner`, `type FlowHooks`, `type RunContext`, `ScriptedPermit`, `ScriptedHalt`, `journalSteps(w, intentId)` (`test/support/flow-rig.ts`); plan 11 Task 20 — `UiBackendManager`; plan 11 Task 13 — `DeviceLease`; plan 11 Task 11 — `memoryWorld`, `type MemoryWorld`, `accountRow`, `deviceRow`, `intentRow`, `T` (`test/support/rows.ts`); plan 11 Task 16 — `RawAdbUiDriver`; plan 11 Task 14 — `RingThreadKeyHasher`; plan 11 Task 6 — `messagesOf`, `type RecordMessage`; plan 11 Task 4 — `dayMinuteOf`, `normalizeObservedText`; plan 05 — `FakeAppium` (`test/fakes/fake-host.fake.ts`); `SendTapPort` (plan 11 Task 10, `src/application/ports/send-tap.port.ts`).
- Produces: `interface WhatsAppFlowEnv { today(): string | null }`; `createWhatsAppFlow(spec: WhatsAppDriverSpec, env: WhatsAppFlowEnv): AppFlow`; test support `class WaSim` (contacts, screens, `sendMode`, `redirects`, `infoNumber`, `draftFilter`, `lookupReads` (WhatsApp's online lookup: the "not on WhatsApp" message after n screen reads; `WaSimAppium.find` re-reads the screen like Appium's implicit wait), `loggedOut` (the app lost its session: launching it shows a screen no rule knows; Task 10's login case), `adb`, `appium`, `notifications`, `customerWrites`, `ownerWrites`, `contact`), `WA_CUSTOMER`, `synSendTap(pkg: WaPackage): SendTapPort & { taps: number }`, `interface WaFlowRig`, `waFlowRig(opts?: { pkg?: WaPackage; customerName?: string | null }): Promise<WaFlowRig>`.

Spec §7.5 "Gönderim" steps 2, 4 and 9 for WhatsApp ("Metin WhatsApp'ta niyetle gelir"; the draft equals the body
byte for byte before the fence; at least one tick is `SENT`, a clock icon 60 s is `UNCONFIRMED{QUEUED_ON_DEVICE}`),
"Karşı tarafın kimliği" (open by `wa.me/<E.164>` with `-p`; "not on WhatsApp" → `RECIPIENT_UNKNOWN`; the first send
to a person reads the contact-info number and records the title; a changed title reads it again; a display name is
never proof), B4. The flow holds data and device steps only — the ten steps, the fence, the journal and at-most-once
are plan 11's `FlowRunner` unchanged. The simulated phone is WhatsApp-SHAPED (synthetic ids, `@syn.invalid`
notification ids): it answers the argv the flow sends, renders the synthetic screens, and is never a claim about the
real app's layout. Its Send button is tapped by `synSendTap`, the test stand-in for `send-tap.ts`, which only ever
holds recorded buttons.

- [ ] **Step 1: Write the failing test**

`v2/services/phone/test/support/wa-sim.ts` (test support):

```ts
// v2/services/phone/test/support/wa-sim.ts — a simulated phone whose app is WhatsApp-SHAPED: it renders the screens of
// the SYNTHETIC spec (wa-synthetic.ts), answers the adb argv the WhatsApp flow sends (wa.me with -p, the launcher, keys,
// `uiautomator dump`, `input tap`), and posts WhatsApp-shaped notifications ("<digits>@syn.invalid"). It drives the
// driver's code against plan 11's FlowRunner without a real app. Synthetic data only (spec §10.6).
import { err, ok, type Clock, type Result } from '@jeeta/kernel';
import type {
  AdbCall, AdbDeviceEntry, AdbErrorCode, AdbPort, AdbResult, LeaseGuard, NotificationPollResult, NotificationRecord,
  NotificationSource, UiDriver, UiElementRef, UiError, UiSelectorChain,
} from '@jeeta/contracts';
import { dayMinuteOf } from '../../src/domain/observations/text';
import type { WaPackage } from '../../src/domain/apps/whatsapp/wa-spec';
import { flattenTree, nodeAtPath, parseUiDump, resolveChain, type UiNode } from '../../src/domain/ui/ui-dump';
import { synChat, synChatList, synContactInfo, synId, synNotOnWhatsApp, synXml, type SynBubble } from './wa-synthetic';

export type WaSimDelivery = 'clock' | 'sent' | 'delivered' | 'read';
export interface WaSimMessage { direction: 'INBOUND' | 'OUTBOUND'; text: string; timeMs: number; delivery: WaSimDelivery | null; sender?: string }
export interface WaSimContact { number: string; name: string | null; onWhatsApp: boolean; group: boolean; muted: boolean; messages: WaSimMessage[]; unread: number; notificationId: number }
export type WaSimScreen = { kind: 'home' } | { kind: 'list' } | { kind: 'chat'; number: string } | { kind: 'info'; number: string } | { kind: 'not-on-wa' } | { kind: 'restricted' } | { kind: 'other' };
const STATUS_DESC: Readonly<Record<WaSimDelivery, string>> = { clock: 'Syn pending', sent: 'Syn sent', delivered: 'Syn delivered', read: 'Syn read' };
const PNG = new Uint8Array([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 0]);

export class WaSim {
  readonly serial = 'emulator-5554';
  readonly contacts = new Map<string, WaSimContact>();
  screen: WaSimScreen = { kind: 'home' };
  compose = '';
  awake = true;
  versionName = '9.9.9-syn';
  appiumDown = false;
  uia2Running = false;
  /** What a Send tap produces: a delivered bubble, a clock icon that never clears, or nothing at all. */
  sendMode: WaSimDelivery | 'drop' = 'delivered';
  /** Test knobs: a wa.me link for one number opens another's chat; the contact info shows another number; the app
   *  alters a pre-filled draft. */
  readonly redirects = new Map<string, string>();
  readonly infoNumber = new Map<string, string>();
  draftFilter: ((t: string) => string) | null = null;
  /** Test knob: WhatsApp's online lookup — a wa.me link to a number without WhatsApp first shows the chat list for this
   *  many screen reads, then the "not on WhatsApp" message (0: at once). */
  lookupReads = 0;
  /** Test knob: the app lost its session — launching it shows a screen no rule knows instead of the chat list (no
   *  logged-out WhatsApp screen is ever recorded, spec B2). */
  loggedOut = false;
  private pendingNotOnWa = 0;
  readonly delivered: Array<{ number: string; text: string }> = [];
  readonly opened: Array<{ url: string; pkg: string | null }> = [];
  readonly adb: AdbPort;
  readonly appium: UiDriver;
  readonly notifications: NotificationSource;
  private nextNotification = 1;

  constructor(private readonly clock: Clock, readonly pkg: WaPackage = 'com.whatsapp.w4b', readonly timeZone = 'Europe/Istanbul') {
    this.adb = new WaSimAdb(this);
    this.appium = new WaSimAppium(this);
    this.notifications = { poll: (_s, packages) => Promise.resolve(this.poll(packages)) };
  }

  /** A WhatsApp user; `name` = saved in the phone's contacts (the header then shows the name, not the number). */
  contact(number: string, opts: { name?: string | null; onWhatsApp?: boolean; group?: boolean; muted?: boolean } = {}): WaSimContact {
    const existing = this.contacts.get(number);
    if (existing) return existing;
    const c: WaSimContact = { number, name: opts.name ?? null, onWhatsApp: opts.onWhatsApp ?? true, group: opts.group ?? false, muted: opts.muted ?? false, messages: [], unread: 0, notificationId: this.nextNotification++ };
    this.contacts.set(number, c);
    return c;
  }
  customerWrites(number: string, text: string, sender?: string): void {
    const c = this.contact(number);
    c.messages.push({ direction: 'INBOUND', text, timeMs: this.clock.wallNow().getTime(), delivery: null, ...(sender === undefined ? {} : { sender }) });
    if (!(this.screen.kind === 'chat' && this.screen.number === number)) c.unread++;
  }
  /** The business owner answers on the phone by hand (a foreign echo for the ledger). */
  ownerWrites(number: string, text: string): void {
    this.contact(number).messages.push({ direction: 'OUTBOUND', text, timeMs: this.clock.wallNow().getTime(), delivery: 'read' });
  }

  private today(): string { return dayMinuteOf(this.clock.wallNow().getTime(), this.timeZone).day; }
  private label(day: string): string {
    if (day === this.today()) return 'TODAY';
    const y = new Date(Date.parse(`${this.today()}T00:00:00Z`) - 86_400_000).toISOString().slice(0, 10);
    return day === y ? 'YESTERDAY' : new Date(`${day}T00:00:00Z`).toLocaleDateString('en-US', { month: 'long', day: 'numeric', year: 'numeric', timeZone: 'UTC' });
  }
  private title(c: WaSimContact): string { return c.name ?? (c.group ? 'Syn group' : c.number.replace(/^\+90(\d{3})(\d{3})(\d{2})(\d{2})$/, '+90 $1 $2 $3 $4')); }

  pageSource(): string {
    const p = this.pkg;
    if (this.pendingNotOnWa > 0) { this.pendingNotOnWa -= 1; if (this.pendingNotOnWa === 0) this.screen = { kind: 'not-on-wa' }; }
    if (this.screen.kind === 'restricted') return synChatList(p, []).replace('text="Chats"', 'text="Your account is restricted right now"');
    switch (this.screen.kind) {
      case 'home': return synXml('com.android.launcher3', [{ id: 'com.android.launcher3:id/workspace' }]);
      case 'other': return synXml(p, [{ id: synId(p, 'welcome'), text: 'Welcome' }]);   // an app screen no rule knows (a logged-out app)
      case 'not-on-wa': return synNotOnWhatsApp(p);
      case 'list': return synChatList(p, [...this.contacts.values()].filter((c) => c.messages.length > 0).map((c) => {
        const last = c.messages[c.messages.length - 1];
        return { title: this.title(c), preview: last?.text ?? '', time: last === undefined ? '' : dayMinuteOf(last.timeMs, this.timeZone).minute, muted: c.muted };
      }));
      case 'info': {
        const c = this.contacts.get(this.screen.number);
        return synContactInfo(p, { name: c === undefined ? '' : this.title(c), number: this.infoNumber.get(this.screen.number) ?? this.screen.number.replace(/^\+90(\d{3})(\d{3})(\d{2})(\d{2})$/, '+90 $1 $2 $3 $4') });
      }
      case 'chat': {
        const c = this.contacts.get(this.screen.number);
        const days: Array<{ label: string; bubbles: SynBubble[] }> = [];
        for (const m of c?.messages ?? []) {
          const dm = dayMinuteOf(m.timeMs, this.timeZone);
          const label = this.label(dm.day);
          if (days[days.length - 1]?.label !== label) days.push({ label, bubbles: [] });
          days[days.length - 1]?.bubbles.push({
            direction: m.direction, text: m.text, time: dm.minute,
            ...(m.delivery === null ? {} : { status: STATUS_DESC[m.delivery] }), ...(m.sender === undefined ? {} : { sender: m.sender }),
          });
        }
        return synChat(p, { title: c === undefined ? '' : this.title(c), days, compose: this.compose });
      }
    }
  }

  // ── what the app does ──────────────────────────────────────────────────────────────────
  openUrl(url: string, pkg: string | null): void {
    this.opened.push({ url, pkg });
    if (pkg !== this.pkg) return;                                           // another app took the link
    const u = new URL(url);
    if (u.host !== 'wa.me') return;
    const number = `+${u.pathname.slice(1)}`;
    const target = this.redirects.get(number) ?? number;
    const c = this.contacts.get(target);
    if (c === undefined || !c.onWhatsApp) {
      if (this.lookupReads > 0) { this.screen = { kind: 'list' }; this.pendingNotOnWa = this.lookupReads; } else this.screen = { kind: 'not-on-wa' };
      return;
    }
    this.screen = { kind: 'chat', number: target };
    c.unread = 0;
    const text = u.searchParams.get('text');
    if (text !== null) this.compose = this.draftFilter ? this.draftFilter(text) : text;
  }
  launch(): void { if (this.screen.kind === 'home') this.screen = this.loggedOut ? { kind: 'other' } : { kind: 'list' }; }
  back(): void {
    switch (this.screen.kind) {
      case 'info': this.screen = { kind: 'chat', number: this.screen.number }; return;
      case 'chat': case 'not-on-wa': this.screen = { kind: 'list' }; this.compose = ''; return;
      default: this.screen = { kind: 'home' };
    }
  }
  tapNode(n: UiNode): boolean {
    const id = (x: string): string => synId(this.pkg, x);
    if (n.resourceId === id('send')) { this.send(); return true; }
    if (n.resourceId === id('title') && this.screen.kind === 'chat') { this.screen = { kind: 'info', number: this.screen.number }; return true; }
    if (n.resourceId === id('list_row') && this.screen.kind === 'list') {
      const title = n.children.find((k) => k.resourceId === id('list_title'))?.text;
      const c = [...this.contacts.values()].find((x) => this.title(x) === title);
      if (c !== undefined) { this.screen = { kind: 'chat', number: c.number }; c.unread = 0; }
      return true;
    }
    return false;
  }
  private send(): void {
    if (this.screen.kind !== 'chat' || this.compose === '' || this.sendMode === 'drop') return;
    const number = this.screen.number;
    this.contact(number).messages.push({ direction: 'OUTBOUND', text: this.compose, timeMs: this.clock.wallNow().getTime(), delivery: this.sendMode });
    if (this.sendMode !== 'clock') this.delivered.push({ number, text: this.compose });
    this.compose = '';
  }
  tapAt(x: number, y: number): void {
    const tree = parseUiDump(this.pageSource());
    const hits = tree === null ? [] : flattenTree(tree).filter((n) => n.bounds !== null && x >= n.bounds.x && x < n.bounds.x + n.bounds.w && y >= n.bounds.y && y < n.bounds.y + n.bounds.h);
    for (let i = hits.length - 1; i >= 0; i--) { const n = hits[i]; if (n !== undefined && this.tapNode(n)) return; }
  }

  private poll(packages: readonly string[]): NotificationPollResult {
    if (!packages.some((p) => this.pkg.startsWith(p))) return { ok: true, records: [], durationMs: 1 };
    const records: NotificationRecord[] = [];
    for (const c of this.contacts.values()) {
      const inbound = c.messages.filter((m) => m.direction === 'INBOUND').slice(-Math.min(c.unread, 25));
      const last = inbound[inbound.length - 1];
      if (c.unread === 0 || last === undefined) continue;
      const shortcut = c.group ? `${c.notificationId}-1@syn-group.invalid` : `${c.number.slice(1)}@syn.invalid`;
      records.push({
        key: `0|${this.pkg}|${c.notificationId}|${shortcut}|10123`, packageName: this.pkg, userId: 0, postedAtMs: last.timeMs, whenMs: last.timeMs,
        channelId: 'syn_msgs', category: 'msg', isGroupSummary: false, isGroupConversation: c.group, shortcutId: shortcut, tag: shortcut,
        title: this.title(c), conversationTitle: null, text: last.text, selfDisplayName: 'Ben',
        messages: inbound.map((m) => ({ text: m.text, timeMs: m.timeMs, sender: m.sender ?? this.title(c), senderKey: null })), extras: {},
      });
    }
    return { ok: true, records, durationMs: 1 };
  }
}

class WaSimAppium implements UiDriver {
  readonly backend = 'appium' as const;
  private session = false;
  constructor(private readonly sim: WaSim) {}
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
  /** Like Appium's implicit wait: the screen is read again (one read per 100 ms of the timeout) until the chain resolves. */
  find(chain: UiSelectorChain, opts: { timeoutMs: number } = { timeoutMs: 0 }): Promise<Result<UiElementRef, UiError>> {
    const d = this.dead();
    if (d) return Promise.resolve(d);
    for (let attempt = 0; ; attempt++) {
      const tree = parseUiDump(this.sim.pageSource());
      const hit = tree === null ? { kind: 'NOT_FOUND' as const } : resolveChain(tree, chain);
      if (hit.kind === 'AMBIGUOUS') return Promise.resolve(err({ code: 'AMBIGUOUS', message: `${hit.count}` }));
      if (hit.kind !== 'NOT_FOUND' && hit.node.bounds !== null) return Promise.resolve(ok({ backend: 'appium', handle: hit.node.path, bounds: hit.node.bounds }));
      if (attempt >= Math.floor(opts.timeoutMs / 100)) return Promise.resolve(err({ code: 'NOT_FOUND', message: chain.map((s) => s.value).join('|') }));
    }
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
    if (n !== null && n.resourceId === synId(this.sim.pkg, 'compose')) this.sim.compose = text;
    return Promise.resolve(n === null ? err({ code: 'NOT_FOUND', message: el.handle }) : ok(undefined));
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

class WaSimAdb implements AdbPort {
  readonly calls: Array<readonly string[]> = [];
  constructor(private readonly sim: WaSim) {}
  serverVersion(): Promise<AdbResult> { return Promise.resolve(text('0029')); }
  listDevices(): Promise<{ ok: true; devices: AdbDeviceEntry[]; durationMs: number }> {
    return Promise.resolve({ ok: true, devices: [{ serial: this.sim.serial, state: 'device', model: 'sdk_gphone64_x86_64' }], durationMs: 1 });
  }
  reconnect(): Promise<AdbResult> { return Promise.resolve(text('reconnecting')); }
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
      return text(`Current Notification Manager state (filtered to '${a[3] ?? ''}'):\n    AppSettings: ${a[3] ?? ''} (10123) importance=DEFAULT userSet=true\n`);
    }
    if (a[0] === 'input' && a[1] === 'tap') { s.tapAt(Number(a[2]), Number(a[3])); return text(''); }
    if (a[0] === 'input' && a[1] === 'keyevent') {
      if (a[2] === 'KEYCODE_BACK') s.back(); else if (a[2] === 'KEYCODE_HOME') s.screen = { kind: 'home' }; else if (a[2] === 'KEYCODE_WAKEUP') s.awake = true;
      return text('');
    }
    if (a[0] === 'am' && a[1] === 'start') {
      const p = a.indexOf('-p');
      const pkg = p >= 0 ? (a[p + 1] ?? null) : null;
      const d = a.indexOf('-d');
      if (d >= 0) s.openUrl(a[d + 1] ?? '', pkg);
      else if (pkg === s.pkg) s.launch();
      return text('Starting: Intent\nStatus: ok\nLaunchState: WARM\n');
    }
    if (cmd === 'dumpsys deviceidle') return text(`  mState=ACTIVE\n  mScreenOn=${String(s.awake)}\n`);
    if (a[0] === 'dumpsys' && a[1] === 'package') return text(`Packages:\n  Package [${a[2] ?? ''}] (1a2b3c):\n    versionCode=1 minSdk=26 targetSdk=34\n    versionName=${s.versionName}\n`);
    if (cmd === 'settings get secure default_input_method') return text('com.android.inputmethod.latin/.LatinIME\n');
    if (a[0] === 'ime') return text('');
    if (a[0] === 'am' && a[1] === 'force-stop') { if ((a[2] ?? '').startsWith('io.appium.uiautomator2.server')) s.uia2Running = false; return text(''); }
    if (a[0] === 'pidof') return text('');
    if (cmd === 'screencap -p') return { ok: true, stdout: PNG, text: '', durationMs: 1 };
    return fail('SPAWN_FAILED', `the simulated phone has no answer for: ${cmd}`);
  }
}
```

`v2/services/phone/test/support/wa-flow-rig.ts` (test support):

```ts
// v2/services/phone/test/support/wa-flow-rig.ts — plan 11's FlowRunner on the WhatsApp-shaped simulated phone, with the
// WhatsApp flow over the SYNTHETIC spec and one inbound message already in the ledger (synthetic data only).
import { err, type Result } from '@jeeta/kernel';
import type { HopMark, JournalStep, UiError } from '@jeeta/contracts';
import type { SendTapPort } from '../../src/application/ports/send-tap.port';
import { RingThreadKeyHasher } from '../../src/adapters/outbound/crypto/thread-key-hasher.adapter';
import { RawAdbUiDriver } from '../../src/adapters/outbound/adb/raw-adb-ui-driver.adapter';
import type { PhoneCore } from '../../src/application/core';
import type { AppFlow } from '../../src/application/flows/app-flow';
import { FlowRunner, type FlowHooks, type RunContext } from '../../src/application/flows/flow-runner';
import { createWhatsAppFlow } from '../../src/application/flows/whatsapp/whatsapp.flow';
import { DeviceLease } from '../../src/application/lease/device-lease';
import { IngestObservations } from '../../src/application/observations/ingest-observations';
import type { AppAccountRecord } from '../../src/application/ports/app-account.repository.port';
import type { DeviceRecord } from '../../src/application/ports/device.repository.port';
import type { IntentRecord } from '../../src/application/ports/intent.repository.port';
import type { ThreadRecord } from '../../src/application/ports/thread.repository.port';
import { UiBackendManager } from '../../src/application/ui/ui-backend-manager';
import type { WaPackage } from '../../src/domain/apps/whatsapp/wa-spec';
import { messagesOf } from '../../src/domain/notifications/candidates';
import { dayMinuteOf } from '../../src/domain/observations/text';
import { FakeAppium } from '../fakes/fake-host.fake';
import { ScriptedHalt, ScriptedPermit } from './flow-rig';
import { memoryWorld, type MemoryWorld } from './memory-world';
import { accountRow, deviceRow, intentRow, T } from './rows';
import { WaSim } from './wa-sim';
import { synId, synSpec } from './wa-synthetic';

export const WA_CUSTOMER = '+905000000001';

/** The Send tap of the synthetic spec — the test stand-in for send-tap.ts, which holds only recorded buttons. */
export function synSendTap(pkg: WaPackage): SendTapPort & { taps: number } {
  const tap = {
    taps: 0,
    async tapSend(input: Parameters<SendTapPort['tapSend']>[0]): Promise<Result<void, UiError>> {
      tap.taps++;
      if (!input.guard.isCurrent() || input.guard.signal.aborted) return err({ code: 'LEASE_STALE', message: 'stale' });
      const b = await input.ui.find([{ strategy: 'resource-id', value: synId(pkg, 'send') }], { timeoutMs: input.timeoutMs });
      return b.ok ? input.ui.tap(b.value, input.guard) : b;
    },
  };
  return tap;
}

export interface WaFlowRig {
  w: MemoryWorld; sim: WaSim; flow: AppFlow; runner: FlowRunner; ingest: IngestObservations; ui: UiBackendManager; lease: DeviceLease;
  permit: ScriptedPermit; halt: ScriptedHalt; sendTap: ReturnType<typeof synSendTap>; hooks: FlowHooks & { onAfterStep: ((s: JournalStep) => void) | null };
  device: DeviceRecord; account: AppAccountRecord; thread: ThreadRecord; replyKey: string;
  context(over?: Partial<IntentRecord>, ctxOver?: Partial<RunContext>): Promise<RunContext>;
}

export async function waFlowRig(opts: { pkg?: WaPackage; customerName?: string | null } = {}): Promise<WaFlowRig> {
  const pkg = opts.pkg ?? 'com.whatsapp.w4b';
  const w = memoryWorld();
  const sim = new WaSim(w.clock, pkg);
  const core = { ...w, hasher: new RingThreadKeyHasher(`pk1:${Buffer.alloc(32, 7).toString('base64')}`), hops: { publishHop: (_m: HopMark): void => undefined } } as MemoryWorld & Pick<PhoneCore, 'hasher' | 'hops'>;
  const d = deviceRow({ serial: sim.serial });
  await w.devices.insertSeen(null as never, d);
  await w.devices.setMode(null as never, T, d.id, 'AUTO', 'test', w.clock.wallNow());
  const device = (await w.devices.get(T, d.id)) as DeviceRecord;
  const account = accountRow(device.id, { packageName: pkg, versionName: sim.versionName });
  w.accounts.rows.push(account);
  const flow = createWhatsAppFlow(synSpec(pkg), { today: () => dayMinuteOf(w.clock.wallNow().getTime(), sim.timeZone).day });
  const ingest = new IngestObservations(core, { automationModeOf: () => Promise.resolve('AUTO') });
  sim.contact(WA_CUSTOMER, { name: opts.customerName === undefined ? 'Kaya' : opts.customerName });
  sim.customerWrites(WA_CUSTOMER, 'Merhaba');
  const polled = await sim.notifications.poll(sim.serial, ['com.whatsapp'], 800);
  const record = polled.ok ? polled.records[0] : undefined;
  const key = record ? flow.threadKeyOf(record) : null;
  if (!record || key === null || key === 'ignore') throw new Error('waFlowRig: no WhatsApp-shaped notification');
  const ingested = await ingest.execute({
    account, key, source: 'NOTIFICATION', backlogBefore: new Date(0), timeZone: sim.timeZone,
    messages: messagesOf(record).map((m) => ({ ...flow.classifyMessage(m, record), timeMs: m.timeMs, day: null, minute: null, ordinalInMinute: null, senderLabel: null, notificationKey: record.key, notifPostedAt: new Date(record.postedAtMs) })),
  });
  const thread = (await w.threads.get(T, ingested.threadId ?? '')) as ThreadRecord;
  const raw = new RawAdbUiDriver({ adb: sim.adb, dumpTimeoutMs: 1_000, callTimeoutMs: 1_000, pollMs: 1 });
  const ui = new UiBackendManager({ appium: sim.appium, raw, adb: sim.adb, appiumStatus: new FakeAppium(), clock: w.clock, callTimeoutMs: 1_000 });
  const permit = new ScriptedPermit();
  const halt = new ScriptedHalt();
  const hooks: WaFlowRig['hooks'] = {
    onAfterStep: null,
    onRestriction: () => Promise.resolve(), onUnknownDialog: () => Promise.resolve(), onSecurityDialog: () => undefined, onVersionChanged: () => Promise.resolve(),
    afterStep(step) { hooks.onAfterStep?.(step); return Promise.resolve(); },
  };
  const sendTap = synSendTap(pkg);
  const runner = new FlowRunner({
    core, ui, adb: sim.adb, permit, halted: halt, sendTap, ingest, sleeper: { sleep: () => Promise.resolve() },
    riskGate: { accepted: () => true, lastReadAgeMs: () => 0 }, hooks, stepTimeoutMs: 200, callTimeoutMs: 1_000,
  });
  const lease = new DeviceLease({ clock: w.clock, scheduler: w.clock, bootId: 'boot' });
  return {
    w, sim, flow, runner, ingest, ui, lease, permit, halt, sendTap, hooks, device, account, thread, replyKey: `obs:${ingested.forwarded[0] ?? ''}`,
    async context(over = {}, ctxOver = {}) {
      const grant = lease.tryAcquire({ holder: 'REPLY' });
      if (grant === null) throw new Error('waFlowRig: lease busy');
      const intent = intentRow({
        appAccountId: account.id, threadId: thread.id, replyToMessageKey: `obs:${ingested.forwarded[0] ?? ''}`, recipientValue: WA_CUSTOMER,
        text: 'Siparişiniz yolda 🚚', state: 'RUNNING', leaseToken: grant.token, startedAt: w.clock.wallNow(), ...over,
      });
      await w.intents.insert(null as never, intent);
      return { intent, account, device, thread: (await w.threads.get(T, thread.id)) as ThreadRecord, flow, grant, knownVersion: sim.versionName, versionValidated: true, recipientIsPairedProbe: false, timeZone: sim.timeZone, ...ctxOver };
    },
  };
}
```

`v2/services/phone/src/application/flows/whatsapp/whatsapp.flow.spec.ts`:

```ts
// v2/services/phone/src/application/flows/whatsapp/whatsapp.flow.spec.ts — the WhatsApp driver on the WhatsApp-shaped
// simulated phone, alone and inside plan 11's ten-step FlowRunner (spec §7.5, B4). Synthetic data only.
import type { ChannelSendSettled, LeaseGuard } from '@jeeta/contracts';
import { FakeClock } from '@jeeta/kernel';
import { journalSteps } from '../../../../test/support/flow-rig';
import { T } from '../../../../test/support/rows';
import { WA_CUSTOMER, waFlowRig, type WaFlowRig } from '../../../../test/support/wa-flow-rig';
import { WaSim } from '../../../../test/support/wa-sim';
import { synSpec } from '../../../../test/support/wa-synthetic';
import { createFlowIo } from '../flow-io';
import { createWhatsAppFlow } from './whatsapp.flow';

const live = (): LeaseGuard => ({ token: 't:1', signal: new AbortController().signal, isCurrent: () => true });
function bare(pkg: 'com.whatsapp.w4b' | 'com.whatsapp' = 'com.whatsapp.w4b') {
  const clock = new FakeClock('2026-10-07T10:00:00.000Z');
  const sim = new WaSim(clock, pkg);
  const flow = createWhatsAppFlow(synSpec(pkg), { today: () => '2026-10-07' });
  const io = createFlowIo({ serial: sim.serial, guard: live(), adb: sim.adb, ui: () => sim.appium, stepTimeoutMs: 500, callTimeoutMs: 500, data: flow.data });
  return { clock, sim, flow, io };
}
const settledOf = (rig: WaFlowRig): ChannelSendSettled[] => rig.w.events.ofType('phone.im-send-settled').map((e) => e.data as ChannelSendSettled);

describe('the WhatsApp flow\'s device steps (spec §7.5 "Gönderim", "Karşı tarafın kimliği")', () => {
  it('opens the chat with wa.me and -p of its own package; the body arrives in the compose field byte for byte', async () => {
    const { sim, flow, io } = bare();
    await sim.appium.ensureSession(sim.serial);
    sim.contact(WA_CUSTOMER, { name: 'Kaya' });
    const body = "Merhaba Ayşe; 'tırnak' $(id) & \"x\"\nikinci satır 😀";
    expect(await flow.openForReply(io, { recipient: { kind: 'PHONE_E164', value: WA_CUSTOMER }, text: body, conversationKey: 'wa:905000000001' })).toEqual({ ok: true, value: undefined });
    expect(sim.opened).toEqual([{ url: `https://wa.me/905000000001?text=${encodeURIComponent(body)}`, pkg: 'com.whatsapp.w4b' }]);
    expect(sim.compose).toBe(body);
    expect(flow.parseThread(sim.pageSource())?.composeText).toBe(body);
  });

  it('a number without WhatsApp is RECIPIENT_UNKNOWN; a non-E.164 recipient is RECIPIENT_MISMATCH; nothing else is opened', async () => {
    const { sim, flow, io } = bare();
    await sim.appium.ensureSession(sim.serial);
    expect(await flow.openForReply(io, { recipient: { kind: 'PHONE_E164', value: '+905000000077' }, text: 'x', conversationKey: 'wa:905000000077' }))
      .toMatchObject({ ok: false, error: { code: 'RECIPIENT_UNKNOWN' } });
    expect(await flow.openForReply(io, { recipient: { kind: 'THREAD_KEY', value: 'wa-id:x' }, text: 'x', conversationKey: 'wa-id:x' }))
      .toMatchObject({ ok: false, error: { code: 'RECIPIENT_MISMATCH' } });
    expect(sim.opened).toHaveLength(1);
  });

  it('waits for WhatsApp\'s online lookup: a "not on WhatsApp" message that shows late is still RECIPIENT_UNKNOWN', async () => {
    const { sim, flow, io } = bare();
    await sim.appium.ensureSession(sim.serial);
    sim.lookupReads = 3;                                                    // the chat list first, the message after three reads
    expect(await flow.openForReply(io, { recipient: { kind: 'PHONE_E164', value: '+905000000077' }, text: 'x', conversationKey: 'wa:905000000077' }))
      .toMatchObject({ ok: false, error: { code: 'RECIPIENT_UNKNOWN' } });
    expect(sim.screen).toEqual({ kind: 'not-on-wa' });
  });

  it('reads a saved contact\'s number from the contact info and comes back; an unsaved contact\'s from the header, without a tap', async () => {
    const { sim, flow, io } = bare();
    await sim.appium.ensureSession(sim.serial);
    sim.contact(WA_CUSTOMER, { name: 'Kaya' });
    sim.contact('+905000000002');
    await flow.openForRead(io, { conversationKey: 'wa:905000000001', identity: { kind: 'PHONE_E164', value: WA_CUSTOMER }, title: 'Kaya' });
    expect(await flow.readIdentity(io)).toEqual({ ok: true, value: { identity: { kind: 'PHONE_E164', value: WA_CUSTOMER }, title: 'Kaya' } });
    expect(sim.screen).toEqual({ kind: 'chat', number: WA_CUSTOMER });
    await flow.openForRead(io, { conversationKey: 'wa:905000000002', identity: { kind: 'PHONE_E164', value: '+905000000002' }, title: null });
    const before = (sim.adb as unknown as { calls: string[][] }).calls.filter((c) => c[0] === 'input').length;
    expect(await flow.readIdentity(io)).toEqual({ ok: true, value: { identity: { kind: 'PHONE_E164', value: '+905000000002' }, title: '+90 500 000 00 02' } });
    expect((sim.adb as unknown as { calls: string[][] }).calls.filter((c) => c[0] === 'input').length).toBe(before);
  });

  it('finds a weak thread only by a single list row whose chat shows the thread\'s messages (C13-6)', async () => {
    const { sim, flow, io } = bare();
    await sim.appium.ensureSession(sim.serial);
    sim.contact(WA_CUSTOMER, { name: 'Kaya' });
    sim.customerWrites(WA_CUSTOMER, 'Sipariş 42 nerede?');
    expect(await flow.openForRead(io, { conversationKey: 'wa-id:x', identity: null, title: 'Kaya', expectTexts: ['Sipariş 42 nerede?'] })).toEqual({ ok: true, value: undefined });
    expect(sim.screen).toEqual({ kind: 'chat', number: WA_CUSTOMER });
    expect(await flow.openForRead(io, { conversationKey: 'wa-id:x', identity: null, title: 'Kaya', expectTexts: ['başka bir mesaj'] }))
      .toMatchObject({ ok: false, error: { code: 'RECIPIENT_MISMATCH' } });
    sim.contact('+905000000003', { name: 'Kaya' }).messages.push({ direction: 'INBOUND', text: 'selam', timeMs: 0, delivery: null });
    expect(await flow.openForRead(io, { conversationKey: 'wa-id:x', identity: null, title: 'Kaya', expectTexts: [] }))
      .toMatchObject({ ok: false, error: { code: 'UI_STEP_FAILED' } });
  });

  it('opens the chat list from a chat by going back, and refuses message requests', async () => {
    const { sim, flow, io } = bare();
    await sim.appium.ensureSession(sim.serial);
    sim.contact(WA_CUSTOMER, { name: 'Kaya' });
    sim.screen = { kind: 'info', number: WA_CUSTOMER };
    expect(await flow.openChatList(io)).toEqual({ ok: true, value: undefined });
    expect(sim.screen).toEqual({ kind: 'list' });
    expect(await flow.acceptMessageRequest(io)).toMatchObject({ ok: false, error: { code: 'UI_STEP_FAILED' } });
  });
});

describe('the WhatsApp flow inside the ten-step FlowRunner (spec §7.5 "Akış", B4)', () => {
  it('sends once: wa.me draft, contact-info proof on the first send, one tick is SENT, the title is recorded', async () => {
    const rig = await waFlowRig();
    rig.sim.sendMode = 'sent';
    const ctx = await rig.context();
    const out = await rig.runner.run(ctx);
    expect(out).toMatchObject({ kind: 'settled', settlement: { state: 'SENT' } });
    expect(journalSteps(rig.w, ctx.intent.id)).toEqual([
      'WAKE', 'VERSION_CHECK', 'OPEN_THREAD', 'VERIFY_SCREEN', 'VERIFY_RECIPIENT', 'READ_CONTACT_INFO', 'READ_THREAD', 'CHECK_STALE',
      'VERIFY_DRAFT', 'PERMIT', 'TAP_INTENDED', 'TAP_DONE', 'VERIFY_BUBBLE', 'CAPTURE_EVIDENCE', 'FINAL_READ', 'GO_HOME', 'LEASE_RELEASED',
    ]);
    expect(rig.sim.delivered).toEqual([{ number: WA_CUSTOMER, text: 'Siparişiniz yolda 🚚' }]);
    expect(rig.sendTap.taps).toBe(1);
    expect((await rig.w.threads.get(T, rig.thread.id))?.recordedTitle).toBe('Kaya');
    expect(settledOf(rig)[0]?.outcome).toMatchObject({ status: 'SENT', externalMessageId: `obs:${ctx.intent.id}` });
    expect(rig.sim.screen).toEqual({ kind: 'home' });
  });

  it('the next send with the recorded title skips the contact info; a changed title reads it again', async () => {
    const rig = await waFlowRig();
    await rig.runner.run(await rig.context());
    const second = await rig.context({ text: 'İkinci yanıt' });
    await rig.runner.run(second);
    expect(journalSteps(rig.w, second.intent.id)).not.toContain('READ_CONTACT_INFO');
    rig.sim.contact(WA_CUSTOMER).name = 'Kaya Ltd';
    const third = await rig.context({ text: 'Üçüncü yanıt' });
    await rig.runner.run(third);
    expect(journalSteps(rig.w, third.intent.id)).toContain('READ_CONTACT_INFO');
    expect((await rig.w.threads.get(T, rig.thread.id))?.recordedTitle).toBe('Kaya Ltd');
  });

  it('a contact info showing another number is RECIPIENT_MISMATCH with zero taps (never a wrong person, R3)', async () => {
    const rig = await waFlowRig();
    rig.sim.infoNumber.set(WA_CUSTOMER, '+90 500 000 00 09');
    const out = await rig.runner.run(await rig.context());
    expect(out).toMatchObject({ kind: 'settled', settlement: { state: 'FAILED', outcomeCode: 'RECIPIENT_MISMATCH', retriable: false } });
    expect(rig.sendTap.taps).toBe(0);
    expect(rig.sim.delivered).toEqual([]);
  });

  it('a draft the app altered is TEXT_MISMATCH before the fence, with zero taps and the field cleared', async () => {
    const rig = await waFlowRig();
    rig.sim.draftFilter = (t) => t.replace('🚚', '');
    const out = await rig.runner.run(await rig.context());
    expect(out).toMatchObject({ kind: 'settled', settlement: { state: 'FAILED', outcomeCode: 'TEXT_MISMATCH', retriable: false } });
    expect(rig.permit.asked).toEqual([]);
    expect(rig.sendTap.taps).toBe(0);
  });

  it('a clock icon that never clears is UNCONFIRMED{QUEUED_ON_DEVICE}; a number not on WhatsApp is RECIPIENT_UNKNOWN [NOT_ON_WHATSAPP]', async () => {
    const rig = await waFlowRig();
    rig.sim.sendMode = 'clock';
    expect(await rig.runner.run(await rig.context())).toMatchObject({ kind: 'settled', settlement: { state: 'UNCONFIRMED', outcomeCode: 'QUEUED_ON_DEVICE' } });
    expect(rig.sendTap.taps).toBe(1);
    rig.sim.contact(WA_CUSTOMER).onWhatsApp = false;
    expect(await rig.runner.run(await rig.context({ text: 'yine' }))).toMatchObject({ kind: 'settled', settlement: { state: 'FAILED', outcomeCode: 'RECIPIENT_UNKNOWN', detail: 'NOT_ON_WHATSAPP' } });
    expect(rig.sendTap.taps).toBe(1);
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/application/flows/whatsapp`
Expected: FAIL with `Cannot find module '../../src/application/flows/whatsapp/whatsapp.flow' from 'test/support/wa-flow-rig.ts'`.

- [ ] **Step 3: Implement**

`v2/services/phone/src/application/flows/app-flow.ts` (C13-6; contracts §6.5(e), D328): plan 12 Task 7 left the line
`export interface ReadTarget { conversationKey: string; identity: ContactAddress | null; title: string | null; lastInboundText?: string | null }`;
replace it with the merged block of contracts §6.5(e) (only `expectTexts` is new; `ReplyTarget` stays as plan 12 left it):

```ts
export interface ReadTarget {
  conversationKey: string; identity: ContactAddress | null; title: string | null; lastInboundText?: string | null;
  /** C13-6: for a weak thread (no identity), the normalised texts of its newest inbound rows; a driver that finds the
   *  chat by its title opens it only when the chat shows them (a display name is never proof, spec §7.5). */
  expectTexts?: readonly string[];
}
```

`v2/services/phone/src/application/flows/whatsapp/whatsapp.flow.ts`:

```ts
// v2/services/phone/src/application/flows/whatsapp/whatsapp.flow.ts — the WhatsApp driver's AppFlow (C11-3): data and
// device steps only; the ten-step send flow, the fence, the journal and the at-most-once rule are plan 11's FlowRunner.
// One factory serves WhatsApp Business (the business account) and WhatsApp (the probe account), each with its own
// recorded spec. Spec §7.5 "Gönderim" (wa.me with -p), "Karşı tarafın kimliği" (recipient proof, contact info).
import { ok, type Result } from '@jeeta/kernel';
import type { ContactAddress, NotificationRecord, UiSelectorChain } from '@jeeta/contracts';
import type { ChatListRow, ThreadQueue } from '../../../domain/apps/thread-queue';
import { phoneFromLabel, waMeUrl } from '../../../domain/apps/whatsapp/wa-labels';
import { classifyWaMessage, isWaLoggedOutNotice, waCannotReproduce, waThreadKeyOf } from '../../../domain/apps/whatsapp/wa-notifications';
import { parseWaChatList, parseWaContactNumber, parseWaThread, waHeaderTitle, waShowsNotOnWhatsApp } from '../../../domain/apps/whatsapp/wa-screens';
import { toDriverData, type WhatsAppDriverSpec } from '../../../domain/apps/whatsapp/wa-spec';
import type { RecordMessage } from '../../../domain/notifications/candidates';
import { normalizeObservedText } from '../../../domain/observations/text';
import type { ThreadKeyInfo } from '../../observations/ingest-observations';
import { failure, type AppFlow, type FlowFailure, type MessageShape, type ReadTarget, type ReplyTarget } from '../app-flow';
import type { FlowIo } from '../flow-io';

export interface WhatsAppFlowEnv {
  /** The device-local date of now ('YYYY-MM-DD'), for "TODAY" / "YESTERDAY" separators; null while the device's time
   *  zone is not read yet (the separators then carry no day). */
  today(): string | null;
}

/** How many BACK presses may take an app from a chat or a contact-info screen to its chat list. */
const MAX_BACKS = 4;

export function createWhatsAppFlow(spec: WhatsAppDriverSpec, env: WhatsAppFlowEnv): AppFlow {
  const data = toDriverData(spec);
  const pkg = spec.packageName;
  const uiFail = (m: string): Result<never, FlowFailure> => failure('UI_STEP_FAILED', m);
  const leaseOr = (code: string, m: string): Result<never, FlowFailure> => (code === 'LEASE_STALE' ? failure('LEASE_LOST', m) : uiFail(m));
  const page = async (io: FlowIo): Promise<Result<string, FlowFailure>> => {
    const s = await io.ui().pageSource();
    return s.ok ? ok(s.value) : leaseOr(s.error.code, s.error.message);
  };
  /** The recorded contact-info frame node: what the screen after a header tap must show. */
  const contactInfoFrame: UiSelectorChain = (spec.screens.find((r) => r.screenClass === 'CONTACT_INFO')?.frameResourceIds ?? [])
    .slice(0, 1).map((value) => ({ strategy: 'resource-id' as const, value }));
  /** Waits up to the step timeout for a recorded node (a screen still in transition after `am start`, a tap or BACK);
   *  never fails by itself — the classification that follows decides. A stale lease is reported at once. */
  const settle = async (io: FlowIo, chain: UiSelectorChain): Promise<Result<void, FlowFailure>> => {
    if (chain.length === 0) return ok(undefined);
    const found = await io.ui().find(chain, { timeoutMs: io.stepTimeoutMs });
    return !found.ok && found.error.code === 'LEASE_STALE' ? failure('LEASE_LOST', found.error.message) : ok(undefined);
  };

  const flow: AppFlow = {
    packageName: pkg,
    data,
    /** The body arrives with the wa.me link (spec §7.5 "Metin WhatsApp'ta niyetle gelir, klavye yoktur"); flow step 4
     *  compares the draft with the body before the fence (D193). */
    textEntry: 'prefilled',
    cannotReproduce: (text) => waCannotReproduce(text),
    threadKeyOf: (record: NotificationRecord): ThreadKeyInfo | 'ignore' | null => waThreadKeyOf(record, spec),
    classifyMessage: (message: RecordMessage, record: NotificationRecord): MessageShape => classifyWaMessage(message, record, spec),
    isLoggedOutNotice: (record) => isWaLoggedOutNotice(record, spec),
    parseThread: (pageSource): ThreadQueue | null => parseWaThread(pageSource, spec, env.today()),
    parseChatList: (pageSource): ChatListRow[] | null => parseWaChatList(pageSource, spec),

    /** Flow step 2, the open half of the recipient proof: the chat is opened in this flow by wa.me/<E.164> with
     *  `-p <package>`; WhatsApp's "not on WhatsApp" message → RECIPIENT_UNKNOWN. WhatsApp looks the number up online
     *  after `am start -W` returns, so the step first waits (up to the step timeout) for the chat's compose field; the
     *  message, when it comes instead, is read after that wait. The header / contact-info half is the runner's
     *  VERIFY_RECIPIENT and READ_CONTACT_INFO (readIdentity below). */
    async openForReply(io: FlowIo, target: ReplyTarget) {
      if (target.recipient.kind !== 'PHONE_E164') return failure('RECIPIENT_MISMATCH', 'WhatsApp sends only to an E.164 number (spec §7.5)');
      const opened = await io.openUrl(waMeUrl(target.recipient.value, target.text), pkg);
      if (!opened.ok) return leaseOr(opened.error.code, opened.error.message);
      const settled = await settle(io, spec.selectors.composeField);
      if (!settled.ok) return settled;
      const src = await page(io);
      if (!src.ok) return src;
      if (waShowsNotOnWhatsApp(src.value, spec)) return failure('RECIPIENT_UNKNOWN', 'WhatsApp says the number is not on WhatsApp');
      return ok(undefined);
    },

    /** A reconciliation read: by number when the thread is strong; a weak thread only through a single chat-list row
     *  with its title, and only when the opened chat shows the inbound texts the notifications delivered for it
     *  (C13-6: a display name is never proof, spec §7.5). */
    async openForRead(io: FlowIo, target: ReadTarget) {
      if (target.identity !== null && target.identity.kind === 'PHONE_E164') {
        const opened = await io.openUrl(waMeUrl(target.identity.value, null), pkg);
        return opened.ok ? ok(undefined) : leaseOr(opened.error.code, opened.error.message);
      }
      if (target.title === null) return uiFail('a weak thread without a title cannot be found on screen');
      const listed = await flow.openChatList(io);
      if (!listed.ok) return listed;
      const src = await page(io);
      if (!src.ok) return src;
      const rows = (parseWaChatList(src.value, spec) ?? []).filter((r) => r.title === target.title);
      if (rows.length !== 1 || rows[0] === undefined) return uiFail(`${rows.length} chat-list rows carry the thread's title`);
      const opened = await flow.openListRow(io, rows[0]);
      if (!opened.ok) return opened;
      const expect = (target.expectTexts ?? []).map(normalizeObservedText).filter((t) => t !== '');
      if (expect.length === 0) return ok(undefined);
      const chat = await page(io);
      if (!chat.ok) return chat;
      const seen = new Set((parseWaThread(chat.value, spec, env.today())?.bubbles ?? []).filter((b) => b.direction === 'INBOUND').map((b) => normalizeObservedText(b.text)));
      return expect.every((t) => seen.has(t)) ? ok(undefined) : failure('RECIPIENT_MISMATCH', 'the chat with this title does not hold the thread\'s messages');
    },

    /** The launcher activity, then BACK until the chat list (a chat or the contact info left open goes back). */
    async openChatList(io: FlowIo) {
      const launched = await io.launch(pkg);
      if (!launched.ok) return leaseOr(launched.error.code, launched.error.message);
      for (let i = 0; i <= MAX_BACKS; i++) {
        const s = await io.screen(data);
        if (!s.ok) return leaseOr(s.error.code, s.error.message);
        if (s.value.screenClass === 'CHAT_LIST') return ok(undefined);
        if (s.value.screenClass !== 'CHAT' && s.value.screenClass !== 'CONTACT_INFO') return uiFail(`expected the chat list, saw ${s.value.screenClass}`);
        const back = await io.key('KEYCODE_BACK');
        if (!back.ok) return leaseOr(back.error.code, back.error.message);
      }
      return uiFail('the chat list did not come back');
    },

    async openListRow(io: FlowIo, row: ChatListRow) {
      const tapped = await io.tapOn([{ strategy: 'structural', value: row.handle }]);
      return tapped.ok ? ok(undefined) : leaseOr(tapped.error.code, tapped.error.message);
    },

    /** Flow step 2's READ_CONTACT_INFO and the weak → strong upgrade (spec §7.5): the header title, then the number on
     *  the contact-info screen opened from the header, then back to the chat. An unsaved contact's header already
     *  shows the number. */
    async readIdentity(io: FlowIo): Promise<Result<{ identity: ContactAddress | null; title: string | null }, FlowFailure>> {
      const before = await page(io);
      if (!before.ok) return before;
      const title = waHeaderTitle(before.value, spec);
      const inTitle = phoneFromLabel(title);
      if (inTitle !== null) return ok({ identity: { kind: 'PHONE_E164', value: inTitle }, title });
      const tapped = await io.tapOn(spec.selectors.chatTitle);
      if (!tapped.ok) return leaseOr(tapped.error.code, tapped.error.message);
      const opened = await settle(io, contactInfoFrame);
      if (!opened.ok) return opened;
      const info = await io.screen(data);
      if (!info.ok) return leaseOr(info.error.code, info.error.message);
      if (info.value.screenClass !== 'CONTACT_INFO') return uiFail(`expected the contact info, saw ${info.value.screenClass}`);
      const identity = parseWaContactNumber(info.value.pageSource, spec);
      const back = await io.key('KEYCODE_BACK');
      if (!back.ok) return leaseOr(back.error.code, back.error.message);
      const returned = await settle(io, spec.selectors.composeField);
      if (!returned.ok) return returned;
      const chat = await io.screen(data);
      if (!chat.ok) return leaseOr(chat.error.code, chat.error.message);
      if (chat.value.screenClass !== 'CHAT') return uiFail(`expected the chat after the contact info, saw ${chat.value.screenClass}`);
      return ok({ identity, title });
    },

    /** WhatsApp has no message-request screen (that is Instagram's, plan 12). */
    acceptMessageRequest() {
      return Promise.resolve(uiFail('WhatsApp has no message requests'));
    },
  };
  return flow;
}
```

- [ ] **Step 4: Run it and see it pass**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/application/flows && pnpm exec tsc -b services/phone && pnpm arch:test`
Expected: `whatsapp.flow.spec.ts` `11 passed` next to plan 11's flow suites (the optional field changes none of them);
`tsc -b` prints nothing; the architecture lane passes (the flow taps Send only through `SendTapPort`).

- [ ] **Step 5: Commit**

Run from the repository root:

```bash
git add v2/services/phone/src/application/flows/whatsapp v2/services/phone/src/application/flows/app-flow.ts \
  v2/services/phone/test/support/wa-sim.ts v2/services/phone/test/support/wa-flow-rig.ts \
  && git commit -m "feat(v2-phone): the WhatsApp flow — open by wa.me, prove the recipient by number, read saved contacts' numbers"
```

### Task 10: The framework deltas on plans 11 and 12 (saved contacts in the sweep, muted chats; the login check is plan 12's)

**Files:**
- Create: `v2/services/phone/src/application/observations/newest-inbound-texts.ts`
- Modify: `v2/services/phone/src/application/observations/reconcile-thread.ts` (plan 11 Task 25, as plan 12 Task 7 left it; C13-5, C13-6, C13-4)
- Modify: `v2/services/phone/src/application/flows/restart-recovery.ts` (plan 11 Task 22, as plan 12 Task 7 left it; C13-6)
- Modify: `v2/services/phone/src/application/apps/app-watch.ts` (plan 11 Task 29, as plan 12 Task 10 left it; C13-4, D330 — `recordMuted` only)
- Test: `v2/services/phone/src/application/observations/whatsapp-reconcile.spec.ts`

**Interfaces:**
- Consumes: Task 9 — `waFlowRig`, `WA_CUSTOMER`, `type WaFlowRig`, `WaSim` (`contacts`, `contact`, `customerWrites`, `screen`, `loggedOut`); Task 6 — `ChatListRow.muted`; Task 9 — `ReadTarget.expectTexts`; plan 12 Task 7 — `ReconcileThread.readOpenChat`'s `titled: { identity: ContactAddress | null } | null` argument, `threadOfTitledRow(appAccountId, row, rows)`, `sameAddress(a, b)`, the `RECONCILE_READ FAILED TITLE_MISMATCH` branch, `ReadTarget.lastInboundText` (`reconcile-thread.ts`, `restart-recovery.ts`); plan 12 Task 10 — `AppWatch.loginTick()` with `LOGIN_MISSES_FOR_LOGGED_OUT = 2`, `AppWatch.touch(appAccountId)`; plan 11 Task 25 — `class ReconcileThread { constructor(d: { core; flows; lease; ui; adb; ingest; merge; riskGate; device; timeZone; stepTimeoutMs; callTimeoutMs; maxListReads? }); execute(job): Promise<JobResult> }`; plan 11 Task 24 — `class MergeIdentity`; plan 11 Task 29 — `class AppWatch { versionTick(); loginTick() }`; plan 11 Task 19 — `createFlowRegistry(entries)` (`src/composition/flows.ts`); plan 11 Tasks 10/11 — `ThreadRepository.{listForAccount, update, findByKey}`, `ObservedMessageRepository.{afterAnchor(tenantId, threadId, anchorObservationId, limit), lastMatched, newestInbound}` (`src/application/ports/observed-message.repository.port.ts`), `AppAccountRepository.{get, recordAppState}`; plan 11 Task 4 — `normalizeObservedText`.
- Produces: `newestInboundTexts(core: { tenantId; observations: Pick<ObservedMessageRepository, 'afterAnchor'> }, threadId): Promise<string[]>`; `readOpenChat`'s `titled` argument gains `texts: readonly string[]` (a weak thread's proof, C13-5); `ReadTarget.expectTexts` passed for weak threads by every `openForRead` caller (C13-6); the thread and account muted rules (C13-4, D330).

Spec §7.5 "Karşı tarafın kimliği" (a saved contact's notification carries no number; the first reconciliation reads
it from the contact info; "Görünen ad benzersiz değildir: iki 'Ahmet' aynı başlık denetiminden geçer ve mesaj yanlış
kişiye gider"), "Süpürme", the muted business chat as an alarm state; contracts §6.5(e) "Sweep" (D328), "Muted"
(D330), "Restriction and login" (D325); Review Focus 1 and 4. Plan 12 Task 7 already maps a chat-list row without a
key to the single non-group thread carrying its title (unique on the screen too) and reads it only when the opened
chat's identity equals the thread's — on WhatsApp that is every saved contact. This task adds only the **weak
thread's proof**: a thread without an identity is proven by the chat showing every one of its newest inbound texts
(at most three), passed as `ReadTarget.expectTexts` to `openForRead` and as `titled.texts` to `readOpenChat`; then
the contact-info number read in the same branch upgrades it. The login check is plan 12's, one rule for every app
(D325): WhatsApp opens on its chat list, so `openChatList` reaches it; a logged-out WhatsApp ends on a screen no rule
knows (no logged-out screen is recorded, spec B2), which is inconclusive, re-checked at the next tick, and the second
miss records `loggedIn: false` without a halt — this task edits nothing in `loginTick`, and the WhatsApp rig's case
below proves that rule on the WhatsApp-shaped phone. (The bound of spec B2 for WhatsApp, ≤ 65 min, rests on the probe,
not on this check.)

- [ ] **Step 1: Write the failing test**

`v2/services/phone/src/application/observations/whatsapp-reconcile.spec.ts`:

```ts
// v2/services/phone/src/application/observations/whatsapp-reconcile.spec.ts — plan 11's reconciliation, sweep and app
// watch with the WhatsApp driver on the WhatsApp-shaped simulated phone: C13-4 … C13-6 and plan 12's login rule (D325).
import { ok } from '@jeeta/kernel';
import { T } from '../../../test/support/rows';
import { WA_CUSTOMER, waFlowRig, type WaFlowRig } from '../../../test/support/wa-flow-rig';
import { createFlowRegistry } from '../../composition/flows';
import { AppWatch } from '../apps/app-watch';
import { MergeIdentity } from './merge-identity';
import { ReconcileThread } from './reconcile-thread';

function reconciler(rig: WaFlowRig) {
  const merged: string[] = [];
  const merge = new MergeIdentity({ core: rig.w, conversation: { mergeContact: (i) => { merged.push(i.weakContactId); return Promise.resolve(ok({ contactId: i.weakContactId })); } } });
  const job = new ReconcileThread({
    core: rig.w, flows: createFlowRegistry([{ accountPackage: 'com.whatsapp.w4b', flow: rig.flow }]), lease: rig.lease, ui: rig.ui, adb: rig.sim.adb,
    ingest: rig.ingest, merge, riskGate: { accepted: () => true, lastReadAgeMs: () => 0 },
    device: () => ({ id: rig.device.id, serial: rig.sim.serial, ready: true }), timeZone: () => rig.sim.timeZone, stepTimeoutMs: 200, callTimeoutMs: 1_000,
  });
  return { job, merged };
}
const codes = (rig: WaFlowRig): string[] => rig.w.journal.rows.filter((r) => r.jobId !== null).map((r) => `${r.step}:${r.code ?? ''}`);
const sweep = (rig: WaFlowRig, job: ReconcileThread) => job.execute({ id: `sweep-${rig.w.journal.rows.length}`, payload: { appAccountId: rig.account.id, threadId: null, trigger: 'SWEEP' } });

describe('the sweep over WhatsApp\'s chat list (C13-5: a saved contact\'s row has no key)', () => {
  it('a named row stands for the one thread with its title; it is read only after the chat proves that thread\'s number', async () => {
    const rig = await waFlowRig();
    rig.sim.customerWrites(WA_CUSTOMER, 'Kargo ne zaman?');
    rig.sim.contact(WA_CUSTOMER).unread = 0;                                // dismissed on the phone: no notification
    await sweep(rig, reconciler(rig).job);
    expect(rig.w.events.ofType('phone.im-inbound-observed').map((e) => (e.data as { text: string }).text)).toEqual(['Merhaba', 'Kargo ne zaman?']);
    expect(rig.w.threads.rows).toHaveLength(1);                            // the same thread, no second one for the same person
    expect(codes(rig)).toContain('RECONCILE_READ:READ_RECEIPT_SENT');
  });

  it('a row with the title of a thread whose number differs is never ingested into it (TITLE_MISMATCH)', async () => {
    const rig = await waFlowRig();
    rig.sim.contacts.delete(WA_CUSTOMER);
    rig.sim.contact('+905000000009', { name: 'Kaya' });                    // another "Kaya" (spec §7.5: display names are not unique)
    rig.sim.customerWrites('+905000000009', 'Ben başka biriyim');
    rig.sim.contact('+905000000009').unread = 0;
    await sweep(rig, reconciler(rig).job);
    expect(codes(rig)).toContain('RECONCILE_READ:TITLE_MISMATCH');
    expect(rig.w.events.ofType('phone.im-inbound-observed')).toHaveLength(1);
  });

  it('a muted business chat marks its thread and the account muted (C13-4, spec §7.5 alarm state)', async () => {
    const rig = await waFlowRig();
    rig.sim.contact(WA_CUSTOMER).muted = true;
    await sweep(rig, reconciler(rig).job);
    expect((await rig.w.threads.get(T, rig.thread.id))?.muted).toBe(true);
    const watch = new AppWatch({ core: rig.w, flows: createFlowRegistry([{ accountPackage: 'com.whatsapp.w4b', flow: rig.flow }]), adb: rig.sim.adb, lease: rig.lease, ui: rig.ui, device: () => ({ id: rig.device.id, serial: rig.sim.serial, ready: true }), resetBaseline: () => undefined, callTimeoutMs: 500, stepTimeoutMs: 200 });
    await watch.versionTick();
    expect((await rig.w.accounts.get(T, rig.account.id))?.muted).toBe(true);
    expect(rig.w.events.ofType('phone.app-state-changed').map((e) => (e.data as { changes: string[] }).changes)).toContainEqual(['MUTED']);
  });
});

describe('weak → strong on WhatsApp (spec §7.5 "ilk uzlaştırma … kişi bilgisi ekranından numarayı okur"; C13-6)', () => {
  it('a thread with no number is opened by its title only when the chat shows its texts, then the contact info names it', async () => {
    const rig = await waFlowRig();
    await rig.w.threads.update(null as never, T, rig.thread.id, { identityKind: null, identityValue: null, contactId: '01900000-0000-7000-8000-00000000c0de' });
    const { job, merged } = reconciler(rig);
    await job.execute({ id: 'weak-1', payload: { appAccountId: rig.account.id, threadId: rig.thread.id, trigger: 'WEAK_IDENTITY' } });
    expect(await rig.w.threads.get(T, rig.thread.id)).toMatchObject({ identityKind: 'PHONE_E164', identityValue: WA_CUSTOMER });
    expect(merged).toEqual(['01900000-0000-7000-8000-00000000c0de']);
  });

  it('a chat with the same title but other messages is not this thread: nothing is upgraded', async () => {
    const rig = await waFlowRig();
    await rig.w.threads.update(null as never, T, rig.thread.id, { identityKind: null, identityValue: null, contactId: '01900000-0000-7000-8000-00000000c0de' });
    rig.sim.contact(WA_CUSTOMER).messages.splice(0);                       // the visible "Kaya" chat holds none of the thread's texts
    rig.sim.contact(WA_CUSTOMER).messages.push({ direction: 'INBOUND', text: 'başka', timeMs: 0, delivery: null });
    const { job, merged } = reconciler(rig);
    await job.execute({ id: 'weak-2', payload: { appAccountId: rig.account.id, threadId: rig.thread.id, trigger: 'WEAK_IDENTITY' } });
    expect(await rig.w.threads.get(T, rig.thread.id)).toMatchObject({ identityKind: null });
    expect(merged).toEqual([]);
    expect(codes(rig)).toContain('RECONCILE_READ:RECIPIENT_MISMATCH');
  });
});

describe('the login check on WhatsApp (plan 12 C12-2, D325)', () => {
  it('a logged-out app ends on a screen no rule knows: re-checked at the next tick, the second miss records loggedIn false without a halt; the chat list clears it', async () => {
    const rig = await waFlowRig();
    await rig.w.accounts.recordAppState(null, T, rig.account.id, { loggedIn: true });
    const watch = new AppWatch({ core: rig.w, flows: createFlowRegistry([{ accountPackage: 'com.whatsapp.w4b', flow: rig.flow }]), adb: rig.sim.adb, lease: rig.lease, ui: rig.ui, device: () => ({ id: rig.device.id, serial: rig.sim.serial, ready: true }), resetBaseline: () => undefined, callTimeoutMs: 500, stepTimeoutMs: 200 });
    watch.touch(rig.account.id);
    rig.sim.loggedOut = true;
    await rig.w.clock.advance(1_800_001);
    await watch.loginTick();
    expect(await rig.w.accounts.get(T, rig.account.id)).toMatchObject({ loggedIn: true, haltedAt: null });     // one miss proves nothing
    await rig.w.clock.advance(60_000);                                    // the next tick checks again at once
    await watch.loginTick();
    expect(await rig.w.accounts.get(T, rig.account.id)).toMatchObject({ loggedIn: false, haltedAt: null });
    rig.sim.loggedOut = false;
    rig.sim.screen = { kind: 'home' };
    await rig.w.clock.advance(1_800_001);
    await watch.loginTick();
    expect((await rig.w.accounts.get(T, rig.account.id))?.loggedIn).toBe(true);
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/application/observations/whatsapp-reconcile.spec.ts`
Expected: FAIL, 2 failed — "a muted business chat marks its thread and the account muted" (`Expected: true, Received:
false`: no chat-list read records a mute) and "a chat with the same title but other messages is not this thread:
nothing is upgraded" (the thread is upgraded: no `expectTexts` reaches the flow, so the chat found by its title is
taken). The other four pass already on plans 11 and 12: the titled row proven by its number (plan 12's branch), the
weak thread whose chat shows its texts, the other "Kaya" (`TITLE_MISMATCH`) and the login rule (plan 12's).

- [ ] **Step 3: Implement**

`v2/services/phone/src/application/observations/newest-inbound-texts.ts`:

```ts
// v2/services/phone/src/application/observations/newest-inbound-texts.ts — what a chat found by its title must show to
// be a weak thread's (contracts §6.5(e) ReadTarget.expectTexts and "Sweep"; plan 13 C13-5, C13-6, D328).
import type { ObservedMessageRepository } from '../ports/observed-message.repository.port';

/** The normalised texts of a thread's newest inbound text rows, at most three, oldest first. */
export async function newestInboundTexts(core: { tenantId: string; observations: Pick<ObservedMessageRepository, 'afterAnchor'> }, threadId: string): Promise<string[]> {
  const rows = await core.observations.afterAnchor(core.tenantId, threadId, null, 500);
  return rows.filter((o) => o.direction === 'INBOUND' && o.kind === 'TEXT' && o.textNorm !== '').slice(-3).map((o) => o.textNorm);
}
```

`v2/services/phone/src/application/observations/reconcile-thread.ts` (as plan 12 Task 7 left it) — eight edits, each
before → after, then one function at the end of the file:

1. `import type { ChatListRow } from '../../domain/apps/thread-queue';` →

```ts
import type { ChatListRow, ThreadQueue } from '../../domain/apps/thread-queue';
import { normalizeObservedText } from '../../domain/observations/text';
```

2. `import type { MergeIdentity } from './merge-identity';` →

```ts
import type { MergeIdentity } from './merge-identity';
import { newestInboundTexts } from './newest-inbound-texts';
```

3. In `readThread`, replace

```ts
    const opened = await r.flow.openForRead(r.io, { conversationKey: thread.conversationKey, identity, title: thread.lastTitle, lastInboundText: newest?.text ?? null });
```

   with

```ts
    // C13-6: a weak thread is opened through its title only when the chat shows the thread's newest inbound texts.
    const expectTexts = identity === null ? await newestInboundTexts(this.d.core, thread.id) : [];
    const opened = await r.flow.openForRead(r.io, { conversationKey: thread.conversationKey, identity, title: thread.lastTitle, lastInboundText: newest?.text ?? null, expectTexts });
```

4. In `readOpenChat`'s parameter type, replace

```ts
    /** D328: set when the chat was opened from a chat-list row without a key, picked by its title (`identity` = the
     *  thread's identity, null for a weak thread); the opened chat must prove the thread before anything is ingested. */
    titled: { identity: ContactAddress | null } | null;
```

   with

```ts
    /** D328: set when the chat was opened from a chat-list row without a key, picked by its title (`identity` = the
     *  thread's identity, null for a weak thread; `texts` = a weak thread's newest inbound texts, C13-5); the opened chat
     *  must prove the thread before anything is ingested. */
    titled: { identity: ContactAddress | null; texts: readonly string[] } | null;
```

5. In the comment above the `titled` branch, replace

```ts
    // thread's. Otherwise nothing is ingested: TITLE_MISMATCH. A weak thread cannot be proven here (plan 13 Task 10 adds
    // its proof by the newest inbound texts, `expectTexts`, inside this branch).
```

   with

```ts
    // thread's — or, for a weak thread (plan 13, C13-5), the chat shows every one of its newest inbound texts (at most
    // three; the number read here then upgrades it). Otherwise nothing is ingested: TITLE_MISMATCH.
```

6. In the `titled` branch, replace

```ts
      if (t.titled.identity === null || proven === null || !this.sameAddress(proven, t.titled.identity)) {
```

   with

```ts
      const byIdentity = t.titled.identity !== null && proven !== null && this.sameAddress(proven, t.titled.identity);
      const byTexts = t.titled.identity === null && !q.isGroup && showsTexts(q, t.titled.texts);
      if (!byIdentity && !byTexts) {
```

7. In `readList`, replace

```ts
      const conversationKey = row.conversationKey ?? existing?.conversationKey ?? null;
      if (conversationKey === null) continue;
```

   with

```ts
      const conversationKey = row.conversationKey ?? existing?.conversationKey ?? null;
      if (conversationKey === null) continue;
      if (existing !== null && row.muted !== undefined && existing.muted !== row.muted) {
        const muted = row.muted;
        await c.uow.run((tx) => c.threads.update(tx, c.tenantId, existing.id, { muted }));             // C13-4, D330
      }
```

8. In `readList`'s `readOpenChat` call, replace

```ts
        isGroupHint: row.isGroup, titled: titled ? { identity: known } : null,
```

   with

```ts
        isGroupHint: row.isGroup,
        titled: titled ? { identity: known, texts: known === null && existing !== null ? await newestInboundTexts(c, existing.id) : [] } : null,
```

9. After the class's closing `}` add:

```ts

/** C13-5: the open chat shows every one of a weak thread's newest inbound texts (none known: no proof). */
function showsTexts(q: ThreadQueue, texts: readonly string[]): boolean {
  const seen = new Set(q.bubbles.filter((b) => b.direction === 'INBOUND').map((b) => normalizeObservedText(b.text)));
  return texts.length > 0 && texts.every((t) => seen.has(t));
}
```

`v2/services/phone/src/application/flows/restart-recovery.ts` (as plan 12 Task 7 left it) — two edits, each before →
after (every `openForRead` caller passes a weak thread's texts, contracts §6.5(e)):

1. `import { createFlowIo } from './flow-io';` →

```ts
import { newestInboundTexts } from '../observations/newest-inbound-texts';
import { createFlowIo } from './flow-io';
```

2. Replace

```ts
          const opened = await flow.openForRead(io, { conversationKey: thread.conversationKey, identity, title: thread.lastTitle, lastInboundText: newest?.text ?? null });
```

   with

```ts
          const expectTexts = identity === null ? await newestInboundTexts(c, thread.id) : [];                  // C13-6
          const opened = await flow.openForRead(io, { conversationKey: thread.conversationKey, identity, title: thread.lastTitle, lastInboundText: newest?.text ?? null, expectTexts });
```

`v2/services/phone/src/application/apps/app-watch.ts` — one edit (D330; `loginTick` is plan 12's and stays as it is).
Replace the whole method

```ts
  /** `muted` = the app's notifications are blocked (spec §7.5: a muted business chat is an alarm state). null = unread. */
  private async recordMuted(appAccountId: string, blocked: boolean | null): Promise<void> {
    if (blocked === null) return;
    const c = this.d.core;
    const before = await c.accounts.get(c.tenantId, appAccountId);
    if (before === null || before.muted === blocked) return;
    await c.accounts.recordAppState(null, c.tenantId, appAccountId, { muted: blocked });
    if (before.muted !== null || blocked) await this.publishAppState((await c.accounts.get(c.tenantId, appAccountId)) ?? before, ['MUTED'], null);
  }
```

with

```ts
  /** `muted` = the app's notifications are blocked, or (C13-4, D330) a non-group chat of a BUSINESS account is muted
   *  inside the app — the drivers' chat-list read records that on the thread; this never clears a thread's mute (spec
   *  §7.5: a muted business chat is an alarm state). null = unread. */
  private async recordMuted(appAccountId: string, blocked: boolean | null): Promise<void> {
    const c = this.d.core;
    const before = await c.accounts.get(c.tenantId, appAccountId);
    if (before === null) return;
    const chatMuted = before.role === 'BUSINESS' && (await c.threads.listForAccount(c.tenantId, appAccountId)).some((t) => t.muted && !t.isGroup);
    const muted = blocked === null ? (chatMuted ? true : null) : blocked || chatMuted;
    if (muted === null || before.muted === muted) return;
    await c.accounts.recordAppState(null, c.tenantId, appAccountId, { muted });
    if (before.muted !== null || muted) await this.publishAppState((await c.accounts.get(c.tenantId, appAccountId)) ?? before, ['MUTED'], null);
  }
```

- [ ] **Step 4: Run it and see it pass**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/application && pnpm exec tsc -b services/phone`
Expected: `whatsapp-reconcile.spec.ts` `6 passed`; plan 11's `reconcile-thread.spec.ts`, `sweep.spec.ts`,
`restart-recovery.spec.ts` and `app-watch.spec.ts`, and plan 12's `reconcile-titled-rows.spec.ts` and
`login-check.spec.ts` stay green (the fixture app's rows all carry a key and its notifications are never blocked; an
Instagram titled row is proven by identity, never by texts); `tsc -b` prints nothing.

- [ ] **Step 5: Commit**

Run from the repository root:

```bash
git add v2/services/phone/src/application/observations/newest-inbound-texts.ts v2/services/phone/src/application/observations/reconcile-thread.ts \
  v2/services/phone/src/application/flows/restart-recovery.ts v2/services/phone/src/application/apps/app-watch.ts \
  v2/services/phone/src/application/observations/whatsapp-reconcile.spec.ts \
  && git commit -m "feat(v2-phone): prove a weak WhatsApp thread by its newest texts in the sweep, and alarm on a muted business chat"
```

### Task 11: The monitor's phone probe port, its bus adapter and its fake — consumed from plan 12 (no code)

**Files:**
- Verify (no edit): `v2/services/monitor/src/application/ports/phone-probe.port.ts`, `v2/services/monitor/src/adapters/outbound/bus/phone-probe.bus-adapter.ts` (+ spec), `v2/services/monitor/test/fakes/phone-probe.fake.ts` (plan 12 Task 15)

**Interfaces:**
- Consumes from plan 12 Task 15 (owner, D327): `interface PhoneProbeObservation { intentState: IntentState | null; intentFailureCode: string | null; businessObservedAt: Date | null; replies: Array<{ text: string; observedAt: Date }>; businessReply: { state: IntentState; outcomeCode: string | null } | null; probeSideHealthy: boolean }`, `interface PhoneProbeClient { send(input: { runId: string; channel: 'WHATSAPP' | 'INSTAGRAM'; depth: ProbeDepth; text: string }): Promise<Result<{ intentId: string }, AppError>>; observe(runId: string): Promise<Result<PhoneProbeObservation, AppError>> }` (`src/application/ports/phone-probe.port.ts`); `class BusPhoneProbeClient implements PhoneProbeClient { constructor(bus: CommandBus) }` (`src/adapters/outbound/bus/phone-probe.bus-adapter.ts`); test fake `class FakePhoneProbeClient` (`sent`, `observeCalls`, `sendError`, `down`, `timeline`, `at(n, observation)`), `quietObservation(over?)` (`test/fakes/phone-probe.fake.ts`).
- Produces: nothing new (Task 12 uses the names above).

Contracts §6.6(e) and D327: the port, its bus adapter and its fake have one owner, plan 12, whose adapter is
channel-agnostic (`channel` passes through to `v2.phone.cmd.probe-send`, D56 key `probe:<runId>`, D236 probe actor) and
whose adapter spec already proves the subjects, the key, the actor, the observation mapping and the unreachable phone.
A WhatsApp copy of those cases would add no coverage, so this task adds none.

- [ ] **Step 1: Confirm the consumed pieces are there**

Run from `v2/`:

```bash
grep -c "export interface PhoneProbeObservation\|export interface PhoneProbeClient" services/monitor/src/application/ports/phone-probe.port.ts
grep -c "export class BusPhoneProbeClient" services/monitor/src/adapters/outbound/bus/phone-probe.bus-adapter.ts
grep -c "export class FakePhoneProbeClient\|export const quietObservation" services/monitor/test/fakes/phone-probe.fake.ts
grep -c "channel: 'WHATSAPP' | 'INSTAGRAM'" services/monitor/src/application/ports/phone-probe.port.ts
```

Expected: `2`, `1`, `2`, `1`. A missing name means plan 12's Task 15 is not merged: stop (it is a dependency).

- [ ] **Step 2: Run plan 12's suites**

Run from `v2/`: `pnpm --filter @jeeta/monitor exec jest --config jest.config.cjs src/adapters/outbound/bus/phone-probe.bus-adapter.spec.ts`
Expected: `Tests: 3 passed, 3 total`.

Nothing is changed or committed in this task.

### Task 12: The monitor's WhatsApp probe — `WHATSAPP` in `PHONE_PROBE_KINDS` and its scenario cases

**Files:**
- Modify: `v2/services/monitor/src/composition/phone-probes.ts` (plan 12 Task 17)
- Create: `v2/services/monitor/src/application/probes/phone-probe.whatsapp.spec.ts` (the WHATSAPP scenario cases, in a file of their own; plan 12's `phone-probe.scenario.spec.ts` keeps its 12 cases unchanged)
- Test: `v2/services/monitor/src/composition/phone-probes.spec.ts` (plan 12 Task 17; modified and appended)

**Interfaces:**
- Consumes from plan 12 Tasks 16–17 (owner, D327): `type PhoneProbeKind = 'WHATSAPP' | 'INSTAGRAM'`, `PHONE_PROBE_POLL_MS = 5_000`, `class PhoneProbeScenario implements ProbeScenario { constructor(kind: PhoneProbeKind, deps: { state; clock; sleeper; signer; client; pollMs? }) }` (`src/application/probes/phone-probe.scenario.ts`, header 'contracts §6.6(e)/(h) Phone scenario (C12-7/C13-9, C12-8/C13-10; owner plan 12, D327)'); `PHONE_PROBE_KINDS: readonly PhoneProbeKind[]`, `phoneProbeScenarios(d: { state; clock; sleeper; signer; client: PhoneProbeClient }): Array<[ProbeKind, ProbeScenario]>` (`src/composition/phone-probes.ts`), already registered in `wiring.ts` with `client: new BusPhoneProbeClient(commands)`; `ProbeRunRecord` (plan 03, `src/application/ports/records.ts`); Task 11's `FakePhoneProbeClient` (`test/fakes/phone-probe.fake.ts`); plan 09's `FakeProbeMarkerSigner`, `RecordingRunIo` (`test/fakes/email-probe.fake.ts`); plan 03's `makeHarness()` (`test/fakes/monitor-harness.ts`), `MonitorState.targets.phone.WHATSAPP`; `FakeClock` from `@jeeta/kernel`; `probeAckText`, `ProbeDepth` from `@jeeta/contracts`. Plan 12's scenario spec (12 cases) is not edited; the new file defines its own run record and clock driver (the same shape as plan 12's module-private `runOf` and `drive`).
- Produces: `PHONE_PROBE_KINDS = ['INSTAGRAM', 'WHATSAPP']`; the WHATSAPP kind registered in the running monitor (`NOT_CONFIGURED` until both WhatsApp accounts are registered, Task 21).

Spec §8.4 last paragraph (the probe confirms the reply from its own notification), §9.1 (K3 WhatsApp: transport every
30 min, full twice a day; a phone probe that never got the lease is deferred, not failed), §9.6; contracts §6.6(h)
"Phone scenario" (one class for both kinds, registered per kind by `PHONE_PROBE_KINDS`), D327; Review Focus 5. Plan 12
owns the class, its registration in `wiring.ts` and every row of the failure-class table in its spec; this task's only
code edit is the kind list. `wiring.ts` is not edited: plan 12 Task 17 already registers whatever `phoneProbeScenarios`
returns. The registration case goes into plan 12's `phone-probes.spec.ts`, after its INSTAGRAM case; the WhatsApp
scenario cases go into their own spec file, `phone-probe.whatsapp.spec.ts` (plan 12's `phone-probe.scenario.spec.ts`
holds its 12 cases and is not edited).

- [ ] **Step 1: Write the failing tests**

`v2/services/monitor/src/composition/phone-probes.spec.ts` — one edit, then one `describe` appended. Replace

```ts
    expect(entries.map(([k]) => k)).toEqual(['INSTAGRAM']);
```

with

```ts
    expect(entries.map(([k]) => k)).toEqual(['INSTAGRAM', 'WHATSAPP']);
```

and append at the end of the file:

```ts

describe('phoneProbeScenarios — WHATSAPP (plan 13; spec §9.1 K3 WhatsApp: transport 30 min, full twice a day)', () => {
  it('registers WHATSAPP after INSTAGRAM, NOT_CONFIGURED until both WhatsApp accounts are known, then READY', async () => {
    const h = makeHarness();
    const entries = phoneProbeScenarios({ state: h.state, clock: h.clock, sleeper: h.clock, signer: new FakeProbeMarkerSigner(), client: new FakePhoneProbeClient() });
    const whatsapp = entries.find(([k]) => k === 'WHATSAPP')?.[1];
    expect(whatsapp?.kind).toBe('WHATSAPP');
    expect(await whatsapp?.readiness()).toBe('NOT_CONFIGURED');
    h.state.targets.phone.WHATSAPP = {
      business: { appAccountId: '0192d000-0000-7000-8000-0000000000c3', deviceId: '0192d000-0000-7000-8000-0000000000d1', identity: '+905000000010', aiEnabled: true },
      probe: { appAccountId: '0192d000-0000-7000-8000-0000000000c4', identity: '+905000000011' },
    };
    expect(await whatsapp?.readiness()).toBe('READY');
    expect(await entries.find(([k]) => k === 'INSTAGRAM')?.[1].readiness()).toBe('NOT_CONFIGURED');   // one channel's accounts never ready the other
  });
});
```

`v2/services/monitor/src/application/probes/phone-probe.whatsapp.spec.ts` (a new file; plan 12's
`phone-probe.scenario.spec.ts` is not edited):

```ts
// v2/services/monitor/src/application/probes/phone-probe.whatsapp.spec.ts — plan 13: plan 12's PhoneProbeScenario for
// WHATSAPP (spec §8.4, §9.1 K3 WhatsApp, §9.6; contracts §6.6(e)/(h) Phone scenario (C12-7/C13-9, C12-8/C13-10; owner
// plan 12, D327)), plan 13 Review Focus 5 — E.164 identities in the signed token, the channel on probe-send, and the
// same deadline discipline. Plan 12's phone-probe.scenario.spec.ts pins every failure-class row for the shared class.
import type { FakeClock } from '@jeeta/kernel';
import { probeAckText, type ProbeDepth } from '@jeeta/contracts';
import { FakeProbeMarkerSigner, RecordingRunIo } from '../../../test/fakes/email-probe.fake';
import { makeHarness } from '../../../test/fakes/monitor-harness';
import { FakePhoneProbeClient } from '../../../test/fakes/phone-probe.fake';
import type { ProbeRunRecord } from '../ports/records';
import { PhoneProbeScenario } from './phone-probe.scenario';

const RUN = '0192d000-0000-7000-8000-00000000e013';
const SYS = { kind: 'system' as const, id: 'monitor:test' };
const T0 = new Date('2026-10-02T00:00:00.000Z');
const seenAt = new Date('2026-10-02T00:01:00.000Z');
const WA_BUSINESS = '+905000000010';
const WA_PROBE = '+905000000011';
const waRunOf = (depth: ProbeDepth): ProbeRunRecord => ({
  id: RUN, kind: 'WHATSAPP', depth, trigger: 'OPERATOR', turns: 1, state: 'RUNNING', failureClass: null, failureCode: null,
  failureTurn: null, retryOfRunId: null, retryNo: 0, requestedBy: SYS, startedAt: T0, finishedAt: null, totalMs: null,
});
/** Advances the fake clock in 5 s steps until the run settles (the scenario polls every PHONE_PROBE_POLL_MS). */
async function drive<T>(clock: FakeClock, p: Promise<T>, stepMs = 5_000): Promise<T> {
  let done = false;
  void p.then(() => { done = true; }, () => { done = true; });
  for (let t = 0; t < 3_600_000 && !done; t += stepMs) await clock.advance(stepMs);
  return p;
}
function waSetup() {
  const h = makeHarness();
  h.state.targets.phone.WHATSAPP = {
    business: { appAccountId: '0192d000-0000-7000-8000-0000000000c3', deviceId: '0192d000-0000-7000-8000-0000000000d1', identity: WA_BUSINESS, aiEnabled: true },
    probe: { appAccountId: '0192d000-0000-7000-8000-0000000000c4', identity: WA_PROBE },
  };
  const client = new FakePhoneProbeClient();
  const inner = new FakeProbeMarkerSigner();
  const signed: Array<{ from: string; to: string }> = [];
  const signer = {
    mailHeader: inner.mailHeader.bind(inner),
    imToken: (runId: string, depth: ProbeDepth, from: string, to: string) => { signed.push({ from, to }); return inner.imToken(runId, depth); },
  };
  const scenario = new PhoneProbeScenario('WHATSAPP', { state: h.state, clock: h.clock, sleeper: h.clock, signer, client });
  return { h, client, signed, scenario, io: new RecordingRunIo() };
}
const waRun = (s: ReturnType<typeof waSetup>, depth: ProbeDepth = 'transport', signal = new AbortController().signal) =>
  drive(s.h.clock, s.scenario.run({ run: waRunOf(depth), deadlineMs: 900_000 }, s.io, signal));

describe('PhoneProbeScenario for WHATSAPP (plan 13, Review Focus 5)', () => {
  it('is READY only with both WhatsApp accounts; INSTAGRAM\'s accounts do not count', async () => {
    expect(await waSetup().scenario.readiness()).toBe('READY');
    const s = waSetup();
    s.h.state.targets.phone.WHATSAPP = null;
    s.h.state.targets.phone.INSTAGRAM = { business: { appAccountId: '0192d000-0000-7000-8000-0000000000c1', deviceId: '0192d000-0000-7000-8000-0000000000d1', identity: 'jeeta-fixture-business', aiEnabled: true }, probe: { appAccountId: '0192d000-0000-7000-8000-0000000000c2', identity: 'jeeta-fixture-probe' } };
    expect(await s.scenario.readiness()).toBe('NOT_CONFIGURED');
  });
  it('transport: probe-send carries channel WHATSAPP and the token signed for the two E.164 identities; the ack passes', async () => {
    const s = waSetup();
    s.client.at(2, { intentState: 'SENT', businessObservedAt: seenAt, replies: [{ text: `Merhaba! ${probeAckText(RUN)}`, observedAt: seenAt }] });
    expect(await waRun(s)).toEqual({ state: 'PASSED' });
    expect(s.client.sent).toEqual([{ runId: RUN, channel: 'WHATSAPP', depth: 'transport', text: `Merhaba, bu kısa bir bağlantı denemesidir. PRB:${RUN}.transport.${'0'.repeat(16)}` }]);
    expect(s.signed).toContainEqual({ from: WA_PROBE, to: WA_BUSINESS });
  });
  it('a WhatsApp probe that never got the lease is DEFERRED; one that was never seen by WhatsApp Business is SYSTEM_SIDE INBOUND_NOT_SEEN, classified before the run deadline', async () => {
    expect(await waRun(waSetup())).toEqual({ state: 'DEFERRED' });
    const s = waSetup();
    s.client.at(2, { intentState: 'SENT' });
    const ac = new AbortController();
    s.h.clock.setTimeout(() => ac.abort(), 900_000);
    expect(await waRun(s, 'transport', ac.signal)).toEqual({ state: 'FAILED', failureClass: 'SYSTEM_SIDE', failureCode: 'INBOUND_NOT_SEEN', failureTurn: 1 });
    expect(ac.signal.aborted).toBe(false);
  });
  it('the WhatsApp probe app logged out (probeSideHealthy false) is PROBE_SIDE, never the business\'s outage', async () => {
    const s = waSetup();
    s.client.at(2, { intentState: 'SENT', businessObservedAt: seenAt, probeSideHealthy: false });
    expect(await waRun(s)).toMatchObject({ failureClass: 'PROBE_SIDE', failureCode: 'PROBE_ACCOUNT_UNAVAILABLE' });
  });
});
```

- [ ] **Step 2: Run them and see them fail**

Run from `v2/`: `pnpm --filter @jeeta/monitor exec jest --config jest.config.cjs src/application/probes/phone-probe.whatsapp.spec.ts src/composition/phone-probes.spec.ts`
Expected: FAIL — in `phone-probes.spec.ts` `Expected: ["INSTAGRAM", "WHATSAPP"], Received: ["INSTAGRAM"]` and, in its
new case, `expect(received).toBe(expected) Expected: "WHATSAPP", Received: undefined`; the four cases of
`phone-probe.whatsapp.spec.ts` pass already (`4 passed`: the class serves any kind) and stay as the WhatsApp half of
Review Focus 5.

- [ ] **Step 3: Implement**

`v2/services/monitor/src/composition/phone-probes.ts` — replace

```ts
export const PHONE_PROBE_KINDS: readonly PhoneProbeKind[] = ['INSTAGRAM'];
```

with

```ts
export const PHONE_PROBE_KINDS: readonly PhoneProbeKind[] = ['INSTAGRAM', 'WHATSAPP'];
```

- [ ] **Step 4: Run them and see them pass**

Run from `v2/`:

```bash
pnpm --filter @jeeta/monitor exec jest --config jest.config.cjs src/application/probes src/composition test/arch
pnpm --filter @jeeta/monitor test
pnpm --filter @jeeta/monitor exec tsc -p tsconfig.json --noEmit
```

Expected: `phone-probe.whatsapp.spec.ts` `4 passed`, plan 12's `phone-probe.scenario.spec.ts` unchanged and green
(`12 passed`), `phone-probes.spec.ts` `2 passed`, plan 09's `email-probe.scenario.spec.ts` unchanged and green; the whole monitor unit lane green; the
type-check exits 0. Plan 03's component test passes `scenarios` overrides, so its runs are unchanged; in production the
WHATSAPP kind stays `NOT_CONFIGURED` until both WhatsApp accounts are registered (Task 21).

- [ ] **Step 5: Commit**

Run from the repository root:

```bash
git add v2/services/monitor/src/composition/phone-probes.ts v2/services/monitor/src/composition/phone-probes.spec.ts \
  v2/services/monitor/src/application/probes/phone-probe.whatsapp.spec.ts \
  && git commit -m "feat(v2-monitor): register the WhatsApp probe on the shared phone probe scenario"
```
