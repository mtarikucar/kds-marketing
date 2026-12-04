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

### Task 13: The recording session on the owner's phone (both WhatsApp apps), sanitised and committed

**Files:**
- Create: `v2/services/phone/test/fixtures/com.whatsapp.w4b/<versionName>/**` (sanitised captures, `notif-<case>.txt`, `manifest.json` with null pointers)
- Create: `v2/services/phone/test/fixtures/com.whatsapp/<versionName>/**` (the same for the probe app)
- Modify: `docs/v2/device-experiments.md` (section "Plan 13 — WhatsApp recordings", contracts §6.5(i))

**Interfaces:**
- Consumes: Tasks 4–5 — `node dist/run.js rec-wa business|probe [--package <pkg>]` (the catalogue `waBusinessSteps` B1–B22, `waProbeSteps` P1–P9); plan 12 Task 12's runbook procedure (`v2/docs/runbooks/instagram-dm.md` §2: build and deploy the experiments package, copy, scan); plan 05 — `phone-setup.md` §9 (the experiments package on the machine), the run-time variables `EXP_SERIAL`, `EXP_BUSINESS_WA_DIGITS`, `EXP_PROBE_WA_DIGITS`; Task 1 — `check-whatsapp-experiments.mjs --recordings`.
- Produces: the committed fixture directories (their `<versionName>` is what the recorder printed — write both into the task report: Tasks 14, 15, 20 and 21 name them); the decision lines `D13-WA-TICKS-READABLE` and `D13-WA-CONTACT-INFO-NUMBER`.

Spec §14 "Sıralama notları" (plans 12 and 13 derive their selectors and parsers from recorded, sanitised dumps; the plan
says how to record, sanitise and derive), §10.6 (the owner reads every sanitised file before it is committed), §10.3
(after the risk acceptance), §7.5 "Prob hesapları" (WhatsApp Business on the business number, WhatsApp on the second
SIM, both on this phone); contracts §6.5(i), D323. **This task is done by the owner on the machine and the phone, with
the executor writing down each result.** It cannot run in CI: no real account ever runs on the emulator (spec §13.1).
It touches only the owner's two accounts: every message goes between the business number and the probe number on the
same phone, and every message text is one of the run's tokens `JRC-<run id>-<nn>`, typed by the recorder.

**Before the session (owner):** the device language is English (US) and both apps' auto-update is off (plan 05
runbook); WhatsApp Business's greeting and away messages are off (plan 05 doctor attestation
`wa-business-auto-messages-off`); WhatsApp Business is logged in on the business number and WhatsApp on the probe
number; "Read receipts" are on in both apps; the probe number is **not** saved as a contact on the phone (step B17 saves
it); **the day before**, send one message (any word: it is masked) from WhatsApp (probe) to the business number, so the
chat shows a `YESTERDAY` separator for B21; the Meta risk acceptance is recorded (console → Kurulum). Build and deploy
the experiments package of this branch (plan 12's runbook `instagram-dm.md` §2 step 1):

```bash
cd ~/kds-marketing/v2 && pnpm --filter @jeeta/phone-experiments build
rm -rf /tmp/jeeta-phone-experiments && pnpm --filter @jeeta/phone-experiments --prod deploy /tmp/jeeta-phone-experiments
```

- [ ] **Step 1: Confirm nothing is recorded yet (the failing check)**

Run from `v2/`: `ls services/phone/test/fixtures/com.whatsapp.w4b services/phone/test/fixtures/com.whatsapp`
Expected: `ls: cannot access …: No such file or directory` for both.

- [ ] **Step 2: Record the business app (owner, on the machine)**

Type the two numbers for this run only (they are never written to a file):

```bash
sudo -u jeeta-phone env EXP_SERIAL=<serial> PATH=/opt/jeeta-phone/node/bin:/usr/bin:/bin \
  EXP_BUSINESS_WA_DIGITS=<business number, +E.164> EXP_PROBE_WA_DIGITS=<probe number, +E.164> \
  node /tmp/jeeta-phone-experiments/dist/run.js rec-wa business
```

The recorder first checks the risk acceptance, then asks you to stop the phone service (`sudo systemctl stop
jeeta-phone` in a second terminal; this pages P1 "phone service down" — acknowledge it on Telegram). Then it walks you
through the catalogue below: it never taps anything — you tap; it opens `wa.me` links, types its tokens into the field
you focused and reads the screen and the notification dump. A capture whose tokens are not on screen is refused (three
tries); a notification case with no record within 60 s is listed under `unrecorded` with its reason (or stops the
session when the case is required: one-text, two-texts, long-text, one-text-saved). Answer an optional step's question
`no` to skip it (it is listed as skipped).

| # | What you do (the recorder prompts each) | Captured | Used for |
|---|---|---|---|
| B1 | nothing | `chat-numeric` (wa.me to the probe) | the header of an unsaved contact (a number), `chatTitle`, `compose` |
| B2 | do **not** tap Send; delete the draft afterwards | `chat-draft` (wa.me with token DRAFT) | the compose field holding a `wa.me` draft, the Send button |
| B3 | in WhatsApp (probe) focus the chat's field, tap Send after the recorder typed | `notif-one-text`, `chat-inbound` | the 1:1 notification (key, number, text); an inbound bubble, its time, `TODAY`, the message list |
| B4 | the same, twice | `notif-two-texts` | `android.messages` with two entries |
| B5a | force-stop WhatsApp (probe) first; send OUT0 from the business chat; wait for one tick | `chat-ticks-sent` | the single "sent" tick (spec §7.5 step 9 "en az tek tik") |
| B5 | send OUT1; do not open the probe's chat | `chat-ticks-delivered` | the "delivered" tick |
| B6 | open the chat in WhatsApp (probe), come back | `chat-ticks-read` | the "read" tick |
| B7 | airplane mode on, send OUT2, then airplane mode off | `chat-ticks-pending` | the clock icon |
| B8 | from the probe: a photo of a plain wall with the caption token; then a 2-second voice note | `notif-media`, `notif-voice`, `chat-media` | media placeholders and captions |
| B9 | from the probe: DEL, then "Delete for everyone" | `notif-deleted`, `chat-deleted` | the deleted text |
| B10 | from the probe: EDIT1, then edit it (the recorder types EDIT2) | `notif-edited`, `chat-edited` | the edit prefix and label |
| B11 | from the probe: react 👍 to OUT1 | `notif-reaction` | the reaction prefix |
| B12 | call the business number from the probe, do not answer, hang up after 10 s | `notif-missed-call` | the call channel |
| B13 | from the probe: the LONG token with 160 words | `notif-long-text`, `chat-long` | the cut text and "Read more" |
| B14 | in the probe create a group "Xx" with the business number and send GRP; then open the group in the business app (optional) | `notif-group`, `chat-group` | the group sign (key shape and flag), the sender line |
| B15 | open the business app's chat list | `chat-list` | rows, titles, previews, times |
| B16 | mute the probe chat (8 hours), then unmute after the capture | `chat-list-muted` | the muted icon (C13-4) |
| B17 | save the probe number as "Prob Hesap"; from the probe send IN4 | `notif-one-text-saved`, `chat-saved` | a saved contact's notification and header (a name) |
| B18 | tap the chat header (contact info), then BACK | `contact-info` | the contact-info screen and its number (weak → strong) |
| B19 | nothing; when "… isn't on WhatsApp" shows, the second capture; then BACK | `not-on-whatsapp-lookup`, `not-on-whatsapp` | the "not on WhatsApp" message and what shows while the lookup runs |
| B20 | open Settings, then "Linked devices"; change nothing | `settings`, `linked-devices` | `SETTINGS_SENSITIVE` |
| B21 | scroll up to the `YESTERDAY` separator (optional) | `chat-yesterday` | the `YESTERDAY` separator |
| B22 | **only** when the gate printed `BRANCH D-WA-SEND-ONE-TAP no`: tap Send by hand, capture the confirmation, confirm by hand (optional) | `send-confirm` | the confirmation button (Task 18) |

At the end the recorder lists every text it would mask — numbers already shown as reserved numbers — and asks for each:
answer **yes** only for the app's own wording every phone shows (button and menu labels, "Send", the tick descriptions
such as "Delivered", "Read", "Pending", `TODAY`, `YESTERDAY`, "Read more", the deleted and edited labels, "isn't on
WhatsApp.", "Settings", "Linked devices"); **no** to every name, message, "about" line and everything you are unsure
of. A masked text costs nothing. Then it writes the fixtures and prints the fixture directory
(`/var/lib/jeeta-phone/experiments/rec-wa-<run>/fixtures/com.whatsapp.w4b/<versionName>/`) and the raw directory. Never
provoked and therefore never recorded (listed by the recorder under `unrecorded`): the login screen, the restriction
screen, the logged-out notice, the update prompt and the "app not responding" dialog — the classifier uses WhatsApp's
documented restriction texts (`WA_DOCUMENTED_RESTRICTION_TEXTS`, UNVERIFIED, D331), and a logout is found by the probe
(spec B2, ≤ 65 min). Start the service again between sittings if the session is interrupted (`sudo systemctl start
jeeta-phone`): the channel must not stay down for long.

While the probe writes token-only messages to the business number, plan 11's `phone.probe-marker` alarm ("an unmarked
message from the probe account") fires once the PROBE account is registered — before Task 21 it is not, so a first
recording raises nothing; a re-recording after an update (Task 22's runbook §3) does: acknowledge it.

- [ ] **Step 3: Record the probe app (owner)**

The same command with `rec-wa probe` (no other change). Its catalogue: P1 `chat-numeric`, P2 `chat-draft` (delete the
draft afterwards), P3 `notif-one-text` (sent from WhatsApp Business) and `chat-inbound`, P4 `chat-ticks-delivered`
(OUT1 sent from the probe, the business chat not opened) and `chat-ticks-read`, P5 `chat-list`, P6 `contact-info` (the
header tapped in the chat with the business), P7 `not-on-whatsapp-lookup` and `not-on-whatsapp`, P8 `settings`, P9
`send-confirm` (only under `D-WA-SEND-ONE-TAP no`). Approve labels the same way.

- [ ] **Step 4: Start the service, copy, scan, read (owner, then executor)**

```bash
sudo systemctl start jeeta-phone            # the P1 incident closes on its own once the service is healthy
V1=<versionName printed for com.whatsapp.w4b>; V2=<versionName printed for com.whatsapp>
sudo cp -r /var/lib/jeeta-phone/experiments/rec-wa-<business run>/fixtures/com.whatsapp.w4b/$V1 ~/kds-marketing/v2/services/phone/test/fixtures/com.whatsapp.w4b/
sudo cp -r /var/lib/jeeta-phone/experiments/rec-wa-<probe run>/fixtures/com.whatsapp/$V2 ~/kds-marketing/v2/services/phone/test/fixtures/com.whatsapp/
sudo chown -R "$USER": ~/kds-marketing/v2/services/phone/test/fixtures/com.whatsapp.w4b ~/kds-marketing/v2/services/phone/test/fixtures/com.whatsapp
cd ~/kds-marketing/v2 && pnpm scan:test-data services/phone/test/fixtures/com.whatsapp.w4b/$V1/* services/phone/test/fixtures/com.whatsapp/$V2/*
```

(create the two `test/fixtures/<package>/` directories first with `mkdir -p` if they do not exist.) Expected: the scan
exits 0. **The owner reads every copied file** (`less` each one; spec §10.6): no name, no message text other than
tokens `JRC-<run>-<nn>` and masks of `x`/`X`/`0`/`*`, no number other than the reserved `+90 500 000 00 01`, `… 02`,
`… 99` and `… 10`, `… 11`, … shapes (also inside `…@s.whatsapp.net` ids), no e-mail address. Any doubt: delete the
copied directory and record again, answering `no` where you were unsure.

- [ ] **Step 5: Record the facts, commit, delete the raw captures**

Run from `v2/`: `node tools/experiments-gate/check-whatsapp-experiments.mjs` (expected: still exit 0). Then append to
`docs/v2/device-experiments.md` a section

```markdown
## Plan 13 — WhatsApp recordings

Recorded on <date> from WhatsApp Business <versionName> and WhatsApp <versionName> (sanitised fixtures under
`v2/services/phone/test/fixtures/`, recorder `rec-wa`). Steps not recorded and why: <the manifests' `unrecorded`
entries other than the five never-provoked screens, or "none">.

- `D13-WA-TICKS-READABLE`: `<yes|no>`
- `D13-WA-CONTACT-INFO-NUMBER`: `<yes|no>`
```

where `D13-WA-TICKS-READABLE` is `yes` when at least one of `chat-ticks-sent`, `chat-ticks-delivered`,
`chat-ticks-read` shows a tick whose content description the owner approved, and `D13-WA-CONTACT-INFO-NUMBER` is
`yes` when `contact-info.appium.xml` of the business recording shows the reserved number `+90 500 000 00 02`. Run
`node tools/experiments-gate/check-whatsapp-experiments.mjs --recordings` (expected: eighteen lines, exit 0). If
`D13-WA-TICKS-READABLE` is `no`, go to Task 16 now. If `D13-WA-CONTACT-INFO-NUMBER` is `no`, append under the section
the line `Concern: the contact-info screen of a saved contact shows no number — replies to saved contacts settle
FAILED{RECIPIENT_MISMATCH} with zero taps and saved contacts whose notification carries no number stay human-only
(WEAK_IDENTITY); unsaved contacts are answered.` (Task 1's gate table; no code changes: the runner fails closed) and
leave `roles.contactInfoNumber` `null` in Task 14. If `chat-ticks-sent` shows no tick literal of its own (the probe
app was delivered anyway), write it under "Steps not recorded".

Commit from the repository root:

```bash
git add v2/services/phone/test/fixtures/com.whatsapp.w4b v2/services/phone/test/fixtures/com.whatsapp docs/v2/device-experiments.md \
  && git commit -m "test(v2-phone): sanitised recordings of WhatsApp Business and WhatsApp for the drivers"
```

Then delete the raw captures: `sudo rm -rf /var/lib/jeeta-phone/experiments/rec-wa-<business run> /var/lib/jeeta-phone/experiments/rec-wa-<probe run>`.

### Task 14: Point the manifests at the recorded nodes, generate both WhatsApp drivers, and test them on the recordings

**Files:**
- Modify: `v2/services/phone/test/fixtures/com.whatsapp.w4b/<versionName>/manifest.json`, `v2/services/phone/test/fixtures/com.whatsapp/<versionName>/manifest.json` (fill `roles`, `literals`, `notification`, `numericDateOrder`)
- Modify: `v2/services/phone/test/recorded/generate-driver-data.spec.ts` (plan 12 Task 21)
- Create (generated by that test): `v2/services/phone/src/domain/apps/com.whatsapp.w4b/driver-spec.generated.ts`, `v2/services/phone/src/domain/apps/com.whatsapp.w4b/selectors.ts`, `v2/services/phone/src/domain/apps/com.whatsapp/driver-spec.generated.ts`, `v2/services/phone/src/domain/apps/com.whatsapp/selectors.ts`
- Test: `v2/services/phone/test/drivers/whatsapp-fixtures.spec.ts`

**Interfaces:**
- Consumes: Task 13 — the two fixture directories and their `versionName`s; Task 8 — `WaManifest`, `loadWaRecording`, `waRecordingsOf`, `waFiles`, `WA_RECORDED_PACKAGES`, `deriveWaSpec`, `WA_GENERATED`, `renderWaSpecModule`, `synManifest()` (a complete example of filled pointers over synthetic screens); plan 12 Task 13 — `FIXTURES_ROOT`, `renderSelectorsModule`; plan 12 Task 21 — `generate-driver-data.spec.ts` (`APPS`, `WRITE`, run with `UPDATE_DRIVER_DATA=1`); Tasks 3, 6, 7 — `toDriverData`, `WhatsAppDriverSpec`, `waSpecProblems`, `parseWaThread`, `parseWaChatList`, `waThreadKeyOf`, `type WaThreadKey`; plan 11 Tasks 2, 6, 8 — `parseUiDump`, `resolveChain`, `parseNotificationDump`, `classifyScreen`; `findPersonalData` (`@jeeta/test-kit`).
- Produces (generated, never edited by hand): `W4B_DRIVER_SPEC`, `WA_DRIVER_SPEC: WhatsAppDriverSpec`; `W4B_PACKAGE = 'com.whatsapp.w4b'`, `SEND_BUTTON_W4B: UiSelectorChain`; `WA_PACKAGE = 'com.whatsapp'`, `SEND_BUTTON_WA: UiSelectorChain`.

Spec §14 "Sıralama notları", §7.5 "Sürücüler" ("Her kural, aynı metnin bir balonun içinde geçtiği kayıtlı dökümlerde
de doğru sonuç vermek zorundadır"), §13.1, §13.2 rule 8; contracts §6.5(b), §6.5(e) "The WhatsApp driver family",
D323; Review Focus 1, 2, 3, 4. The executor reads the sanitised XML and notification files and fills, per package, the
pointers of `manifest.json` the recorder left null — they only **point** at recorded nodes; the generator
(`deriveWaSpec`, run by plan 12's `generate-driver-data.spec.ts`) reads every id and literal from them, refuses what is
not there, and writes the two generated modules of each package: the spec and its `selectors.ts` with the Send chain.
Nothing is pasted by hand.

- [ ] **Step 1: Write the failing tests**

`v2/services/phone/test/drivers/whatsapp-fixtures.spec.ts` (`test/` is outside plan 01c's X10 scan of `src/`, so it may
import the `SEND_BUTTON_*` constants):

```ts
// v2/services/phone/test/drivers/whatsapp-fixtures.spec.ts — the WhatsApp drivers against the sanitised recordings
// committed under test/fixtures/<package>/<versionName>/ (spec §13.1: "Sürücüler arındırılmış arayüz dökümleri
// üzerinde birim testiyle"; §14 "Sıralama notları"). It proves the generated spec is what the recording derives, the
// generated Send chain of selectors.ts is the recorded one, every chain resolves to exactly one node on both UI
// backends' formats, the screens classify as recorded, a customer's text never halts the channel, the thread parser
// reads the bubbles carrying the run's tokens and the notification rules key the recorded records (Review Focus 1–4).
import { join } from 'node:path';
import type { ScreenClass, UiSelectorChain } from '@jeeta/contracts';
import { findPersonalData } from '@jeeta/test-kit';
import { W4B_DRIVER_SPEC } from '../../src/domain/apps/com.whatsapp.w4b/driver-spec.generated';
import { SEND_BUTTON_W4B } from '../../src/domain/apps/com.whatsapp.w4b/selectors';
import { WA_DRIVER_SPEC } from '../../src/domain/apps/com.whatsapp/driver-spec.generated';
import { SEND_BUTTON_WA } from '../../src/domain/apps/com.whatsapp/selectors';
import { parseWaChatList, parseWaThread } from '../../src/domain/apps/whatsapp/wa-screens';
import { waThreadKeyOf, type WaThreadKey } from '../../src/domain/apps/whatsapp/wa-notifications';
import { toDriverData, type WhatsAppDriverSpec } from '../../src/domain/apps/whatsapp/wa-spec';
import { parseNotificationDump } from '../../src/domain/notifications/parse-dumpsys';
import { classifyScreen } from '../../src/domain/screens/classify-screen';
import { parseUiDump, resolveChain } from '../../src/domain/ui/ui-dump';
import { FIXTURES_ROOT } from '../recorded/manifest';
import { deriveWaSpec } from '../recorded/whatsapp/derive-wa-spec';
import { loadWaRecording, waFiles } from '../recorded/whatsapp/wa-manifest';

/** The packages this plan drives: the business app and the probe app, each with the version its spec was derived from. */
const DRIVERS: ReadonlyArray<{ spec: WhatsAppDriverSpec; send: UiSelectorChain }> = [
  { spec: W4B_DRIVER_SPEC, send: SEND_BUTTON_W4B },
  { spec: WA_DRIVER_SPEC, send: SEND_BUTTON_WA },
];
/** The screen class each recording-script screen must classify as (Task 13's table); other names are not asserted. */
function expectedClass(name: string): ScreenClass | null {
  if (name.startsWith('chat-list')) return 'CHAT_LIST';
  if (name.startsWith('chat-')) return 'CHAT';
  if (name.startsWith('contact-info')) return 'CONTACT_INFO';
  if (name === 'settings' || name === 'linked-devices' || name === 'account') return 'SETTINGS_SENSITIVE';
  return null;
}
const HOSTILE = 'Your account is restricted right now';

for (const { spec, send } of DRIVERS) {
  const recording = loadWaRecording(join(FIXTURES_ROOT, spec.packageName, spec.versionName));
  const manifest = recording.manifest;
  const files = waFiles(recording);
  const data = toDriverData(spec);
  const screen = (name: string, format: 'appium' | 'uiautomator'): string => {
    const f = manifest.screens[name];
    const text = f === undefined ? undefined : files.get(f[format]);
    if (text === undefined) throw new Error(`${spec.packageName} ${spec.versionName}: screen ${name} (${format}) is not recorded`);
    return text;
  };
  const chatScreens = Object.keys(manifest.screens).filter((n) => n.startsWith('chat-') && !n.startsWith('chat-list'));

  describe(`${spec.packageName} ${spec.versionName} — the recording`, () => {
    it('holds sanitised data only (spec §10.6, rule 13)', () => {
      for (const [name, text] of [...files, ['manifest.json', JSON.stringify(manifest)] as const]) expect({ name, found: findPersonalData(text, { file: name }) }).toEqual({ name, found: [] });
      expect(manifest).toMatchObject({ packageName: spec.packageName, versionName: spec.versionName, identities: { self: '+905000000001', counterpart: '+905000000002' } });
    });

    it('derives exactly the generated spec and the Send chain of selectors.ts', () => {
      const derived = deriveWaSpec(manifest, files);
      expect(derived.spec).toEqual(spec);
      expect(derived.sendButton).toEqual(send);
    });

    it('resolves every chain to exactly one node in both formats (Appium page source and uiautomator dump)', () => {
      for (const format of ['appium', 'uiautomator'] as const) {
        const draft = parseUiDump(screen('chat-draft', format));
        if (draft === null) throw new Error('chat-draft is not a dump');
        for (const chain of [spec.selectors.composeField, spec.selectors.chatTitle, send]) expect({ format, chain, kind: resolveChain(draft, chain).kind }).toEqual({ format, chain, kind: 'found' });
        for (const name of chatScreens) {
          const tree = parseUiDump(screen(name, format));
          if (tree === null) throw new Error(`${name} is not a dump`);
          expect({ name, format, kind: resolveChain(tree, spec.selectors.messageList).kind }).toEqual({ name, format, kind: 'found' });
        }
      }
    });

    it('classifies each recorded screen as the script recorded it, in both formats', () => {
      for (const name of Object.keys(manifest.screens)) {
        const want = expectedClass(name);
        if (want === null) continue;
        for (const format of ['appium', 'uiautomator'] as const) expect({ name, format, got: classifyScreen(screen(name, format), data).screenClass }).toEqual({ name, format, got: want });
      }
    });

    it('a customer writing the restriction text into a bubble, a chat-list preview or a contact name never halts the channel (spec §7.5)', () => {
      const in1 = manifest.tokens['IN1'] ?? '(no IN1 token)';
      const inbound = screen('chat-inbound', 'appium');
      expect(inbound).toContain(in1);
      expect(classifyScreen(inbound.split(in1).join(HOSTILE), data).screenClass).toBe('CHAT');
      const list = screen('chat-list', 'appium');
      const rows = parseWaChatList(list, spec) ?? [];
      const title = rows[0]?.title ?? null;
      if (title === null) throw new Error('chat-list has no row');
      expect(classifyScreen(list.split(`"${title}"`).join(`"${HOSTILE}"`), data).screenClass).toBe('CHAT_LIST');
      const info = screen('contact-info', 'appium');
      const masked = /text="(X[x ]*)"/.exec(info)?.[1];
      if (masked === undefined) throw new Error('contact-info has no masked name');
      expect(classifyScreen(info.split(`"${masked}"`).join(`"${HOSTILE}"`), data).screenClass).toBe('CONTACT_INFO');
    });

    it('reads the inbound bubble carrying the run\'s token and the outbound delivery states the recording holds', () => {
      const q = parseWaThread(screen('chat-inbound', 'appium'), spec, '2026-10-02');
      expect(q?.bubbles.some((b) => b.direction === 'INBOUND' && b.text.includes(manifest.tokens['IN1'] ?? '(no IN1 token)'))).toBe(true);
      const states = chatScreens.flatMap((n) => (parseWaThread(screen(n, 'appium'), spec, '2026-10-02')?.bubbles ?? []).filter((b) => b.direction === 'OUTBOUND').map((b) => b.delivery));
      expect(states.some((s) => s === 'sent' || s === 'delivered' || s === 'read')).toBe(true);   // D13-WA-TICKS-READABLE
      expect(states).not.toContain(null);                                                             // every outbound bubble has a known state
    });

    it('keys the recorded notifications: a one-to-one chat by the counterpart\'s number, a group as a group', () => {
      for (const [name, file] of Object.entries(manifest.notifications)) {
        const records = (parseNotificationDump(files.get(file) ?? '', 0) ?? []).filter((r) => r.packageName === spec.packageName);
        const keys = records.map((r) => waThreadKeyOf(r, spec)).filter((k): k is WaThreadKey => k !== null && k !== 'ignore');
        if (name === 'one-text') {
          expect(keys).toHaveLength(1);
          expect(keys[0]).toMatchObject({ isGroup: false, ...(spec.notifications.numberPattern === null ? {} : { identity: { kind: 'PHONE_E164', value: manifest.identities.counterpart } }) });
        }
        if (name === 'group') expect(keys.length > 0 && keys.every((k) => k.isGroup)).toBe(true);
      }
    });
  });
}
```

`v2/services/phone/test/recorded/generate-driver-data.spec.ts` (plan 12 Task 21) — replace

```ts
import { GENERATED, RECORDED_PACKAGES, renderDataModule, renderSelectorsModule } from './render-data';
```

with

```ts
import { GENERATED, RECORDED_PACKAGES, renderDataModule, renderSelectorsModule } from './render-data';
import { waSpecProblems } from '../../src/domain/apps/whatsapp/wa-spec';
import { deriveWaSpec } from './whatsapp/derive-wa-spec';
import { renderWaSpecModule, WA_GENERATED } from './whatsapp/render-wa';
import { WA_RECORDED_PACKAGES, waFiles, waRecordingsOf } from './whatsapp/wa-manifest';
```

and append at the end of the file:

```ts

// Plan 13 (D323): the WhatsApp packages, derived by test/recorded/whatsapp/ from their newest recording into
// src/domain/apps/<package>/driver-spec.generated.ts and selectors.ts (Send chain only).
describe.each(WA_RECORDED_PACKAGES)('generated driver spec of %s', (pkg) => {
  it('equals the derivation of its newest recording (regenerate: UPDATE_DRIVER_DATA=1)', () => {
    const recordings = waRecordingsOf(pkg);
    const newest = recordings[recordings.length - 1];
    if (newest === undefined) throw new Error(`no recording of ${pkg} under test/fixtures/${pkg}/: record it first (runbook whatsapp.md §3)`);
    const { spec, sendButton } = deriveWaSpec(newest.manifest, waFiles(newest));
    expect(waSpecProblems(spec)).toEqual([]);
    const names = WA_GENERATED[pkg];
    const modules: Record<string, string> = {
      'driver-spec.generated.ts': renderWaSpecModule(spec, names),
      'selectors.ts': renderSelectorsModule(pkg, spec.versionName, sendButton, names),
    };
    for (const [file, text] of Object.entries(modules)) {
      const path = join(APPS, pkg, file);
      if (WRITE) { mkdirSync(dirname(path), { recursive: true }); writeFileSync(path, text); }
      expect(existsSync(path) ? readFileSync(path, 'utf8') : `(${path} is missing)`).toBe(text);
    }
  });
});
```

- [ ] **Step 2: Run them and see them fail**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs test/drivers test/recorded/generate-driver-data.spec.ts`
Expected: FAIL — `whatsapp-fixtures.spec.ts` with `Cannot find module '../../src/domain/apps/com.whatsapp.w4b/driver-spec.generated'`;
`generated driver spec of com.whatsapp.w4b …` (and of `com.whatsapp`) with `com.whatsapp.w4b <versionName>: manifest.json
roles, literals and notification are not filled in yet (plan 13 Task 14 Step 3)`; plan 12's Instagram cases stay
green.

- [ ] **Step 3: Fill the pointers and generate**

For each package directory (`com.whatsapp.w4b/<versionName>/`, then `com.whatsapp/<versionName>/`): in `manifest.json`
replace the four `null`s — `roles`, `literals`, `notification`, `numericDateOrder` — as below; leave every other field
as the recorder wrote it (`tokens` names the token of each step label: `DRAFT`, `IN1`, `OUT1`, …). A `Locator` is
`{ "screen": "<capture>", "resourceId": "<id>" }` (add `"nth": <k>` for the k-th node with that id), `{ "screen":
"<capture>", "textContains": "<text>" }` (a token or an approved literal), `{ "screen": "<capture>", "contentDesc":
"<approved description>" }` or `{ "screen": "<capture>", "path": "<index path>" }`; copy every id and text **from the
file**, never from memory. Read `<capture>.appium.xml` (the node's attributes are on one line). The probe app's
directory (`com.whatsapp`) holds only the P-captures of Task 13 Step 3 (`chat-numeric`, `chat-draft`, `chat-inbound`,
`chat-ticks-delivered`, `chat-ticks-read`, `chat-list`, `contact-info`, `not-on-whatsapp-lookup`, `not-on-whatsapp`,
`settings`) and `notif-one-text.txt`: point each role at the P-capture of the same name, set every role or literal whose
capture is not there to the table's `null` / `[]` / omitted value, use `chat-ticks-read`'s OUT1 row for `bubbleRows` and
`bubbleStatus`, and list `chat-numeric`, `contact-info` and `chat-list` nodes under `customerText`.

| Manifest field | Capture | Point at |
|---|---|---|
| `roles.compose` | `chat-draft` | `{ textContains: <tokens.DRAFT> }` — the compose field holding the draft |
| `roles.send` | `chat-draft` | the clickable node next to the compose field whose `content-desc` is the approved "Send": `{ contentDesc: "Send" }` (or its `resourceId`) |
| `roles.messageList` | `chat-inbound` | the nearest ancestor of the IN1 bubble with `scrollable="true"` and a resource id |
| `roles.chatTitle` | `chat-numeric` | the header node whose text is the reserved counterpart number `+90 500 000 00 02` |
| `roles.chatPane` | — | `null` (the evidence crop is the message list) unless a recorded ancestor spans exactly the visible chat |
| `roles.bubbleRows` | `chat-inbound`, `chat-ticks-read` | the row container (the message list's child with a resource id) of the IN1 bubble and of the OUT1 bubble (one entry when both carry the same id) |
| `roles.bubbleText` | `chat-inbound` | `{ textContains: <tokens.IN1> }` |
| `roles.bubbleTime` | `chat-inbound` | the node inside that row whose text is the masked time label (`00:00`) |
| `roles.bubbleStatus` | `chat-ticks-read` | the node inside the OUT1 row whose `content-desc` is the approved tick description |
| `roles.daySeparator` | `chat-inbound` | the node whose text is the approved `TODAY` |
| `roles.caption` | `chat-media` | `{ textContains: <tokens.CAP> }` (`null` if `chat-media` was not recorded) |
| `roles.groupMarker` | `chat-group` | the node inside the GRP row that holds the sender's masked name (`null` if B14's capture was skipped) |
| `roles.readMore` | `chat-long` | the node with the approved "Read more" text (`null` if `chat-long` shows none) |
| `roles.media` | `chat-media` | `{ "image": <the image node of the photo row>, "voice-note": <the play button or seek bar of the voice row> }` (omit a kind not recorded) |
| `roles.contactInfo` | `contact-info` | a frame node that exists on this screen only (not inside the info card): its resource id |
| `roles.contactInfoNumber` | `contact-info` | `{ textContains: "+90 500 000 00 02" }`; `null` when `D13-WA-CONTACT-INFO-NUMBER` is `no` |
| `roles.chatList`, `chatListRow`, `chatListRowTitle`, `chatListRowPreview`, `chatListRowTime` | `chat-list` | the scrollable list; the clickable row container; the row's title node; the node holding the last message (its token); the row's time label |
| `roles.chatListRowMuted` | `chat-list-muted` | the node present in the muted row and absent from the same row in `chat-list` (`null` if it shows none) |
| `roles.sensitive` | `settings`, `linked-devices` | one frame node unique to each screen |
| `roles.customerText` | `chat-numeric`, `chat-saved`, `contact-info`, `chat-list` | every node whose text the counterpart controls: the header title, the contact-info name and "about" nodes, the chat-list title and preview nodes |
| `literals.delivery` | `chat-ticks-read`, `chat-ticks-delivered`, `chat-ticks-sent`, `chat-ticks-pending` | `{ "read": { "at": <status node of OUT1 in chat-ticks-read>, "attr": "content-desc" }, "delivered": <status node of OUT1 in chat-ticks-delivered>, "sent": <status node of OUT0 in chat-ticks-sent>, "clock": <status node of OUT2 in chat-ticks-pending> }` (omit `sent` only when `chat-ticks-sent` shows no tick of its own: a reply to a customer whose phone is off then settles `UNCONFIRMED{OUTCOME_UNKNOWN, TAP_UNVERIFIED}` instead of `SENT`) |
| `literals.today`, `literals.yesterday` | `chat-inbound`, `chat-yesterday` | the separator nodes (`yesterday` `[]` if B21 was skipped) |
| `literals.deleted`, `literals.edited`, `literals.readMore` | `chat-deleted`, `chat-edited`, `chat-long` | the approved label nodes (`[]` when not recorded) |
| `literals.notOnWhatsApp` | `not-on-whatsapp` | the dialog's message node, with `"part"` = its approved words after the reserved number (e.g. `"isn't on WhatsApp."` exactly as the file shows); `not-on-whatsapp-lookup` is only evidence of the wait and is pointed at by no role |
| `literals.restriction` | — | `[]` (not provokable; the documented texts apply) |
| `notification.keyField` | — | the recorded `D-NOTIF-STABLE-ID-WA` |
| `notification.numberPattern` | `notif-one-text.txt` | a regex over that field's value with one capture group around the reserved number's digits: for `shortcut` or `tag` the value is the messaging id, e.g. `^(\\d{8,15})@s\\.whatsapp\\.net$`; for `key` anchor on its id part only, e.g. `\\|(\\d{8,15})@s\\.whatsapp\\.net\\|` (the sanitiser rewrote the key's notification id and uid, which the live key carries unchanged); `null` when the value holds no number |
| `notification.groupFlag`, `groupKeyPattern` | `notif-group.txt` | the recorded `D-NOTIF-GROUP-FLAG-WA`; a regex matching the group record's id and not the one-text one (e.g. its domain part, escaped and anchored with `$`) |
| `notification.ignoreChannelIds`, `callChannelIds` | `notif-missed-call.txt` | `[]` and the `channel=` of the missed-call record (`[]` when not recorded) |
| `notification.media` | `notif-media.txt`, `notif-voice.txt` | one entry per recorded kind: `{ "kind": "image", "prefix": <the approved text before the caption>, "placeholders": [<the approved text of a photo without caption>] }` |
| `notification.deletedTexts`, `reactionPrefixes`, `editPrefixes` | `notif-deleted.txt`, `notif-reaction.txt`, `notif-edited.txt` | the approved texts (`[]` when not recorded) |
| `numericDateOrder` | — | `null` unless a separator with a numeric date was recorded (`"MDY"` or `"DMY"` as it reads) |

Then generate, from `v2/`:

```bash
UPDATE_DRIVER_DATA=1 pnpm --filter @jeeta/phone exec jest --config jest.config.cjs test/recorded/generate-driver-data.spec.ts
```

Expected: every case passes and four new files exist under `services/phone/src/domain/apps/com.whatsapp{.w4b,}/`. A
failure names what is wrong — `<role>: …` (a pointer that finds nothing, several nodes, or a node without
a resource id: fix that manifest entry from the file), `"…" is not a kept interface text` (the owner did not approve
that literal: record again, Task 13, approving it — never type it by hand), `a screen-rule node lies inside a
customer-text container` (point at a narrower node, or name a container in `extraContainerIds`), or a
`waSpecProblems` line (`no server-reached delivery literal (D13-WA-TICKS-READABLE)`: Task 16; anything else: the
pointer the line names).

- [ ] **Step 4: Run them and see them pass**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs test/drivers test/recorded && pnpm exec tsc -b services/phone && pnpm arch:test && pnpm scan:test-data`
Expected: `whatsapp-fixtures.spec.ts` `14 passed` (seven per package); the generator green for all four packages;
`tsc -b` prints nothing; the architecture lane passes (the `SEND_BUTTON_*` constants sit only in `selectors.ts`); the
scan exits 0. Read both generated `selectors.ts`: each holds only the package name and the Send chain. A failure here is
information about the recording, never a reason to edit a generated value: "derives exactly the generated spec" fails
when the generated module is stale (generate again); "classifies each recorded screen" fails when a screen-rule node is
not unique to its screen (point `roles.contactInfo` / `roles.sensitive` / `roles.compose` at a node that is); "a
customer writing the restriction text … never halts the channel" fails when a customer-text node lies outside every
container (add its nearest id-carrying ancestor to `extraContainerIds`); "reads the inbound bubble …" fails on a tick
description the owner did not approve.

- [ ] **Step 5: Commit**

Run from the repository root:

```bash
git add v2/services/phone/test/fixtures/com.whatsapp.w4b v2/services/phone/test/fixtures/com.whatsapp \
  v2/services/phone/test/recorded/generate-driver-data.spec.ts v2/services/phone/test/drivers \
  v2/services/phone/src/domain/apps/com.whatsapp.w4b v2/services/phone/src/domain/apps/com.whatsapp \
  && git commit -m "feat(v2-phone): generate the WhatsApp Business and WhatsApp drivers from the recordings, proven on them"
```

### Task 15: Production wiring — both WhatsApp flows in the registry, the phone's date, both Send buttons

**Files:**
- Modify: `v2/services/phone/src/composition/flows.ts` (plan 11 Task 19), `v2/services/phone/src/composition/messaging.ts` and `v2/services/phone/src/composition/wiring.ts` (plan 11 Task 37), `v2/services/phone/src/adapters/outbound/apps/send-tap.ts` and `send-tap.spec.ts` (plan 11 Task 17)
- Test: `v2/services/phone/src/composition/flows.whatsapp.spec.ts`

**Interfaces:**
- Consumes: Task 14 — `W4B_DRIVER_SPEC`, `WA_DRIVER_SPEC`, `W4B_PACKAGE`, `SEND_BUTTON_W4B`, `WA_PACKAGE`, `SEND_BUTTON_WA` (generated), the recorded `chat-draft` captures; Task 9 — `createWhatsAppFlow`, `WhatsAppFlowEnv`; Task 8 — `loadWaRecording` (`test/recorded/whatsapp/wa-manifest.ts`); plan 12 Task 13 — `FIXTURES_ROOT` (`test/recorded/manifest.ts`); plan 11 Task 19 — `FlowEntry`, `PRODUCTION_FLOWS`, `createFlowRegistry`; plan 11 Task 37 — `buildMessaging(d: MessagingDeps): Messaging`, the `timeZone` read in `messaging.ts`, the `flows:` argument in `wiring.ts`; plan 11 Task 17 — `SendTap`, `SEND_BUTTONS`; plan 11 Task 4 — `dayMinuteOf(ms: number, timeZone: string): { day: string; minute: string }`.
- Produces: `whatsappFlowEntries(env: WhatsAppFlowEnv): FlowEntry[]`; `Messaging.deviceTimeZone(): string | null` (C13-8); the production registry holding `com.whatsapp.w4b` and `com.whatsapp`; `SendTap` registered for both packages.

Spec §7.5 (one driver per app; the probe app has its own flow for `probe-send`), "Gözlem defteri" (labels are read in the
phone's own zone), §13.2 rule 8; C13-8. Until the business version is validated (Task 21) every customer send is still
refused `UNVALIDATED_APP_VERSION` by plan 11's runner; only the paired probe may be written to (canary).

- [ ] **Step 1: Write the failing test**

`v2/services/phone/src/composition/flows.whatsapp.spec.ts`:

```ts
// v2/services/phone/src/composition/flows.whatsapp.spec.ts — the production registry carries WhatsApp Business and
// WhatsApp on their recorded specs (Task 15), and the one Send tap knows both recorded Send buttons (spec §13.2 rule 8).
import { join } from 'node:path';
import { ok, type Result } from '@jeeta/kernel';
import type { LeaseGuard, UiDriver, UiElementRef, UiError, UiSelectorChain } from '@jeeta/contracts';
import { SendTap } from '../adapters/outbound/apps/send-tap';
import { W4B_DRIVER_SPEC } from '../domain/apps/com.whatsapp.w4b/driver-spec.generated';
import { WA_DRIVER_SPEC } from '../domain/apps/com.whatsapp/driver-spec.generated';
import { toDriverData, type WhatsAppDriverSpec } from '../domain/apps/whatsapp/wa-spec';
import { parseUiDump, resolveChain } from '../domain/ui/ui-dump';
import { FIXTURES_ROOT } from '../../test/recorded/manifest';
import { loadWaRecording } from '../../test/recorded/whatsapp/wa-manifest';
import { createFlowRegistry, PRODUCTION_FLOWS, whatsappFlowEntries } from './flows';

const SPECS: readonly WhatsAppDriverSpec[] = [W4B_DRIVER_SPEC, WA_DRIVER_SPEC];
const fixture = (spec: WhatsAppDriverSpec, screen: string): string => {
  const rec = loadWaRecording(join(FIXTURES_ROOT, spec.packageName, spec.versionName));
  const f = rec.manifest.screens[screen];
  if (f === undefined) throw new Error(`${spec.packageName}: ${screen} not recorded`);
  return rec.read(f.appium);
};

/** A UiDriver over one recorded page source: find resolves the chain on it, tap records the node. */
function recordedScreen(xml: string): UiDriver & { tapped: string[] } {
  const tree = parseUiDump(xml);
  const tapped: string[] = [];
  return {
    backend: 'appium', tapped,
    ensureSession: () => Promise.resolve(ok(undefined)), endSession: () => Promise.resolve(), pageSource: () => Promise.resolve(ok(xml)),
    find(chain: UiSelectorChain): Promise<Result<UiElementRef, UiError>> {
      const hit = tree === null ? { kind: 'NOT_FOUND' as const } : resolveChain(tree, chain);
      if (hit.kind !== 'found' || hit.node.bounds === null) return Promise.resolve({ ok: false, error: { code: 'NOT_FOUND', message: hit.kind } });
      return Promise.resolve(ok({ backend: 'appium', handle: hit.node.path, bounds: hit.node.bounds }));
    },
    setText: () => Promise.resolve(ok(undefined)), readText: () => Promise.resolve(ok('')),
    tap(el: UiElementRef, _g: LeaseGuard) { tapped.push(el.handle); return Promise.resolve(ok(undefined)); },
    screenshotPng: () => Promise.resolve(ok(new Uint8Array())),
  };
}
const guard: LeaseGuard = { token: 'boot:1', signal: new AbortController().signal, isCurrent: () => true };

describe('the production WhatsApp wiring (C13-8, Task 15)', () => {
  it('registers each WhatsApp package on its recorded spec, text pre-filled by wa.me', () => {
    const registry = createFlowRegistry([...PRODUCTION_FLOWS, ...whatsappFlowEntries({ today: () => '2026-10-02' })]);
    for (const spec of SPECS) {
      const flow = registry.get(spec.packageName);
      expect(flow?.data).toEqual(toDriverData(spec));
      expect(flow?.textEntry).toBe('prefilled');
    }
  });

  it('the one Send tap taps the recorded Send button of each package once; an unknown package gets no tap', async () => {
    for (const spec of SPECS) {
      const ui = recordedScreen(fixture(spec, 'chat-draft'));
      expect(await new SendTap().tapSend({ targetPackage: spec.packageName, ui, guard, timeoutMs: 1_000 })).toEqual({ ok: true, value: undefined });
      expect(ui.tapped).toHaveLength(1);
    }
    const other = recordedScreen(fixture(W4B_DRIVER_SPEC, 'chat-draft'));
    expect(await new SendTap().tapSend({ targetPackage: 'com.example.other', ui: other, guard, timeoutMs: 1_000 })).toMatchObject({ ok: false, error: { code: 'NOT_FOUND' } });
    expect(other.tapped).toEqual([]);
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/composition/flows.whatsapp.spec.ts`
Expected: FAIL with `TypeError: (0 , _flows.whatsappFlowEntries) is not a function`.

- [ ] **Step 3: Implement**

`v2/services/phone/src/composition/flows.ts` — after `import type { AppFlow } from '../application/flows/app-flow';` add

```ts
import { createWhatsAppFlow, type WhatsAppFlowEnv } from '../application/flows/whatsapp/whatsapp.flow';
import { W4B_DRIVER_SPEC } from '../domain/apps/com.whatsapp.w4b/driver-spec.generated';
import { WA_DRIVER_SPEC } from '../domain/apps/com.whatsapp/driver-spec.generated';
```

and at the end of the file add

```ts

/** Plan 13: WhatsApp Business for the BUSINESS account and WhatsApp for the PROBE account, each on the spec derived
 *  from its recording (Task 14). `env.today` is the phone's own date (C13-8). */
export function whatsappFlowEntries(env: WhatsAppFlowEnv): FlowEntry[] {
  return [
    { accountPackage: 'com.whatsapp.w4b', flow: createWhatsAppFlow(W4B_DRIVER_SPEC, env) },
    { accountPackage: 'com.whatsapp', flow: createWhatsAppFlow(WA_DRIVER_SPEC, env) },
  ];
}
```

`v2/services/phone/src/composition/messaging.ts` — in `interface Messaging`, after the line ending
`accounts: AccountAdmin; activeDevice: () => ActiveDevice | null;` add

```ts
  /** C13-8: the phone's time zone as last read (null until a device answered). */
  deviceTimeZone: () => string | null;
```

and in the object `buildMessaging` returns, after the line
`    intentRunner, restart, reader, ui, lease, watch, functional, ingest, accounts: new AccountAdmin({ core }), activeDevice,`
add `    deviceTimeZone: () => timeZone,`.

`v2/services/phone/src/composition/wiring.ts` — four edits:

1. `import { createFlowRegistry, PRODUCTION_FLOWS } from './flows';` →

```ts
import { createFlowRegistry, PRODUCTION_FLOWS, whatsappFlowEntries } from './flows';
import { dayMinuteOf } from '../domain/observations/text';
```

2. Before `  const messaging: Messaging = buildMessaging({` add

```ts
  // C13-8: WhatsApp's "TODAY" / "YESTERDAY" separators are days in the phone's own zone, which messaging reads.
  let messagingRef: Messaging | null = null;
  const deviceDay = (): string | null => {
    const zone = messagingRef?.deviceTimeZone() ?? null;
    return zone === null ? null : dayMinuteOf(clock.wallNow().getTime(), zone).day;
  };
```

3. In the `buildMessaging({ … })` argument, `flows: overrides.flows ?? createFlowRegistry(PRODUCTION_FLOWS),` →
   `flows: overrides.flows ?? createFlowRegistry([...PRODUCTION_FLOWS, ...whatsappFlowEntries({ today: deviceDay })]),`.
4. Before `  const jobRunner = new JobRunner({` add `  messagingRef = messaging;`.

`v2/services/phone/src/adapters/outbound/apps/send-tap.ts` — after the `SEND_BUTTON_FIXTURECHAT` import add

```ts
import { SEND_BUTTON_W4B, W4B_PACKAGE } from '../../../domain/apps/com.whatsapp.w4b/selectors';
import { SEND_BUTTON_WA, WA_PACKAGE } from '../../../domain/apps/com.whatsapp/selectors';
```

and in `SEND_BUTTONS`, after `  [FIXTURE_PACKAGE]: SEND_BUTTON_FIXTURECHAT,` add

```ts
  [W4B_PACKAGE]: SEND_BUTTON_W4B,
  [WA_PACKAGE]: SEND_BUTTON_WA,
```

(Plan 12's Instagram import lines and entries stay where they are; the WhatsApp lines go right after the fixture app's.) Plan 11's
`v2/services/phone/src/adapters/outbound/apps/send-tap.spec.ts` uses WhatsApp Business as its example of a package
*without* a button; in its case "a package without a registered button taps nothing; a stale guard taps nothing",
replace `targetPackage: 'com.whatsapp.w4b'` with `targetPackage: 'com.example.chat'` (still unregistered).

- [ ] **Step 4: Run it and see it pass**

Run from `v2/`:

```bash
pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/composition test/drivers
pnpm --filter @jeeta/phone test
pnpm exec tsc -b services/phone && pnpm arch:test
pnpm --filter @jeeta/phone test:contract
```

Expected: `flows.whatsapp.spec.ts` `2 passed` (it reads the recorded `chat-draft` through plan 12's loader; a spec, so it may import `test/`); the whole phone unit lane green; `tsc -b` prints nothing; the
architecture lane passes; the contract lane (plan 11's channel-gateway suite and component test, which pass their own
fixture-app registry as an override) stays green.

- [ ] **Step 5: Commit**

Run from the repository root:

```bash
git add v2/services/phone/src/composition/flows.ts v2/services/phone/src/composition/messaging.ts v2/services/phone/src/composition/wiring.ts \
  v2/services/phone/src/adapters/outbound/apps/send-tap.ts v2/services/phone/src/adapters/outbound/apps/send-tap.spec.ts \
  v2/services/phone/src/composition/flows.whatsapp.spec.ts \
  && git commit -m "feat(v2-phone): register the WhatsApp Business and WhatsApp flows and their recorded Send buttons"
```

### Task 16: Contingency — WhatsApp Business stays human-only (`D-WA-LINK-OPENS-BUSINESS` = `no`, `D-NOTIF-STABLE-ID-WA` = `none`, `D13-WA-TICKS-READABLE` = `no`, or `D-WA-LINK-TEXT-EXACT` = `no` with `D-SETVALUE-EXACT-WA` = `no` or `D-SETVALUE-ENABLES-SEND-WA` ≠ `yes`)

**Runs only when** `node tools/experiments-gate/check-whatsapp-experiments.mjs --recordings` prints at least one of
`BRANCH D-WA-LINK-OPENS-BUSINESS no`, `BRANCH D-NOTIF-STABLE-ID-WA none`, `BRANCH D13-WA-TICKS-READABLE no`, or
`BRANCH D-WA-LINK-TEXT-EXACT no` together with `BRANCH D-SETVALUE-EXACT-WA no` or a `D-SETVALUE-ENABLES-SEND-WA`
value other than `yes`. Otherwise skip to Task 17.

**Files:**
- Modify: `v2/services/phone/src/composition/flows.ts`, `v2/services/phone/src/composition/flows.whatsapp.spec.ts`
- Modify: `docs/v2/device-experiments.md`

**Interfaces:**
- Consumes: Task 15 — `whatsappFlowEntries`, the spec file; plan 11 C11-2 — an account without a flow is `HUMAN_ONLY` (`NO_DRIVER`).
- Produces: a registry without `com.whatsapp.w4b`; the Concern recorded.

Spec §7.5 (the recipient is proven by `wa.me` opening WhatsApp Business; delivery is proven by a tick; the inbound key is
stable), §14 ("cihaz deneyleri … tutmazsa"): when one of these cannot hold, an automated WhatsApp reply could reach the
wrong person, be sent unverified or be unkeyable, so the business app gets **no flow**: plan 11 keeps the account
`HUMAN_ONLY` (`NO_DRIVER`) and the operator answers on the phone. The probe flow stays (it costs nothing), but the owner
does **not** register the probe account (Task 21), so the WhatsApp probe stays `NOT_CONFIGURED` instead of failing every
30 minutes.

- [ ] **Step 1: Write the failing test** — in `flows.whatsapp.spec.ts`, replace the first case with:

```ts
  it('WhatsApp Business has no flow (Task 16: the recorded experiments forbid it); the probe app keeps its flow', () => {
    const registry = createFlowRegistry([...PRODUCTION_FLOWS, ...whatsappFlowEntries({ today: () => '2026-10-02' })]);
    expect(registry.get('com.whatsapp.w4b')).toBeNull();
    expect(registry.get('com.whatsapp')?.data).toEqual(toDriverData(WA_DRIVER_SPEC));
  });
```

- [ ] **Step 2: Run it and see it fail** — `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/composition/flows.whatsapp.spec.ts`
from `v2/`; expected: FAIL with `expect(received).toBeNull()`.

- [ ] **Step 3: Implement** — in `flows.ts` delete the line
`    { accountPackage: 'com.whatsapp.w4b', flow: createWhatsAppFlow(W4B_DRIVER_SPEC, env) },` and the now unused
`W4B_DRIVER_SPEC` import, and change the doc comment's first sentence to `Plan 13 Task 16: WhatsApp for the PROBE
account only — WhatsApp Business stays human-only (the recorded experiments in docs/v2/device-experiments.md).`
Append to the "Plan 13 — WhatsApp recordings" section of `docs/v2/device-experiments.md`:
`Concern: WhatsApp Business is not automated — <the BRANCH lines that hold>. The operator answers WhatsApp on the phone;
the WhatsApp probe is not configured.`

- [ ] **Step 4: Run it and see it pass** — `pnpm --filter @jeeta/phone test && pnpm exec tsc -b services/phone` from
`v2/`; expected: the unit lane green (`flows.whatsapp.spec.ts` `2 passed`), `tsc -b` prints nothing. Tasks 17–21 are
then skipped (Task 20's drill and Task 21's canary need the business flow); Task 22 records the human-only mode.

- [ ] **Step 5: Commit**

```bash
git add v2/services/phone/src/composition/flows.ts v2/services/phone/src/composition/flows.whatsapp.spec.ts docs/v2/device-experiments.md \
  && git commit -m "feat(v2-phone): keep WhatsApp Business human-only where the device experiments forbid automation"
```

### Task 17: Contingency — the `wa.me` text is not exact (`D-WA-LINK-TEXT-EXACT` = `no`, with `D-SETVALUE-EXACT-WA` = `yes` and `D-SETVALUE-ENABLES-SEND-WA` = `yes`)

**Runs only when** the gate prints `BRANCH D-WA-LINK-TEXT-EXACT no`, `BRANCH D-SETVALUE-EXACT-WA yes` and
`BRANCH D-SETVALUE-ENABLES-SEND-WA yes`. Otherwise skip to Task 18.

**Files:**
- Modify: `v2/services/phone/src/application/flows/whatsapp/whatsapp.flow.ts`, `whatsapp.flow.spec.ts`, `v2/services/phone/test/support/wa-sim.ts`
- Modify: `docs/v2/contracts.md` (C13-15, its Task 17 sentence: out of the **Conditional** list, D335)

**Interfaces:**
- Consumes: plan 11 Task 21 — the runner's step 7 for `textEntry: 'after-tap-intended'` (types with `setText` after `TAP_INTENDED`, compares, clears and reads the queue on a mismatch).
- Produces: `createWhatsAppFlow(...).textEntry === 'after-tap-intended'`; `wa.me` links without `text`.

Spec §7.5 step 7 ("Yazma, çitten ve `TAP_INTENDED`'dan sonra yapılır") and the decision table row of
`D-WA-LINK-TEXT-EXACT`: when WhatsApp alters a pre-filled body, the body is typed by `setValue` after the fence, the
Instagram order of steps 4/7; plan 11's runner already implements it.

- [ ] **Step 1: Write the failing test** — in `whatsapp.flow.spec.ts`:
  1. In the case "opens the chat with wa.me and -p of its own package; the body arrives in the compose field byte for
     byte", rename it to `'opens the chat with wa.me and -p of its own package, without a text (Task 17)'` and replace
     its last three `expect` lines with:

```ts
    expect(sim.opened).toEqual([{ url: 'https://wa.me/905000000001', pkg: 'com.whatsapp.w4b' }]);
    expect(sim.compose).toBe('');
    expect(flow.textEntry).toBe('after-tap-intended');
```

  2. Replace the case "a draft the app altered is TEXT_MISMATCH before the fence, with zero taps and the field cleared" with:

```ts
  it('a typed text the app altered is TEXT_MISMATCH after the fence, the field cleared and nothing sent (step 7)', async () => {
    const rig = await waFlowRig();
    rig.sim.draftFilter = (t) => t.replace('🚚', '');
    const out = await rig.runner.run(await rig.context());
    expect(out).toMatchObject({ kind: 'settled', settlement: { state: 'FAILED', outcomeCode: 'TEXT_MISMATCH', retriable: false } });
    expect(rig.sendTap.taps).toBe(0);
    expect(rig.sim.compose).toBe('');
    expect(rig.sim.delivered).toEqual([]);
  });
```

- [ ] **Step 2: Run it and see it fail** — `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/application/flows/whatsapp`
from `v2/`; expected: FAIL in both cases (`sim.opened` carries `?text=`; the altered case settles before the fence).

- [ ] **Step 3: Implement** — in `whatsapp.flow.ts`: `textEntry: 'prefilled',` → `textEntry: 'after-tap-intended',`
(and its doc comment → `/** Task 17 (D-WA-LINK-TEXT-EXACT = no): the body is typed by setValue after TAP_INTENDED,
 *  flow step 7 (spec §7.5). */`); in `openForReply`, `waMeUrl(target.recipient.value, target.text)` →
`waMeUrl(target.recipient.value, null)`. In `test/support/wa-sim.ts`, class `WaSimAppium`, method `setText`, replace
`    if (n !== null && n.resourceId === synId(this.sim.pkg, 'compose')) this.sim.compose = text;` with
`    if (n !== null && n.resourceId === synId(this.sim.pkg, 'compose')) this.sim.compose = text !== '' && this.sim.draftFilter ? this.sim.draftFilter(text) : text;`.
In `docs/v2/contracts.md` (D335): in §6.5(e)'s **Conditional** list of typing options, cut the Task 17 sentence of the
C13-15 bullet (`Task 17 (\`D-WA-LINK-TEXT-EXACT\` = \`no\`): the WhatsApp flow's \`textEntry\` is …`) and add after the
paragraph "The reply and read targets …" the sentence `WhatsApp text entry (plan 13 C13-15, applied by its Task 17:
\`D-WA-LINK-TEXT-EXACT\` = \`no\`): the WhatsApp flow's \`textEntry\` is \`'after-tap-intended'\` and \`wa.me\` carries no
\`text\`.` Run `pnpm contracts:check` from `v2/` (exit 0: no extracted block changed).

- [ ] **Step 4: Run it and see it pass** — `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/application src/composition test/drivers && pnpm exec tsc -b services/phone`
from `v2/`; expected: green (`whatsapp.flow.spec.ts` `11 passed`); `tsc -b` prints nothing. Task 20's drill then
exercises step 7 on the real app.

- [ ] **Step 5: Commit**

```bash
git add v2/services/phone/src/application/flows/whatsapp v2/services/phone/test/support/wa-sim.ts docs/v2/contracts.md \
  && git commit -m "feat(v2-phone): type the WhatsApp body after the fence where wa.me does not carry it exactly"
```

### Task 18: Contingency — WhatsApp asks to confirm a send (`D-WA-SEND-ONE-TAP` = `no`)

**Runs only when** the gate prints `BRANCH D-WA-SEND-ONE-TAP no`. Otherwise skip to Task 19.

**Files:**
- Modify: `v2/services/phone/test/recorded/whatsapp/wa-manifest.ts`, `v2/services/phone/test/recorded/whatsapp/derive-wa-spec.ts`, `v2/services/phone/test/recorded/generate-driver-data.spec.ts`, `v2/services/phone/test/drivers/whatsapp-fixtures.spec.ts`
- Modify: `v2/services/phone/src/adapters/outbound/apps/send-tap.ts`; regenerated: `v2/services/phone/src/domain/apps/com.whatsapp.w4b/selectors.ts`, `v2/services/phone/src/domain/apps/com.whatsapp/selectors.ts`
- Create: `v2/services/phone/src/adapters/outbound/apps/send-tap.confirm.spec.ts`
- Modify: `v2/services/phone/test/fixtures/com.whatsapp.w4b/<versionName>/manifest.json` (and the probe app's), `docs/v2/contracts.md` (C13-15, its Task 18 sentence)

**Interfaces:**
- Consumes: Task 8 — `WaManifest`, `deriveWaSpec`, `DerivedWaDriver`, `LocatorSchema`; Task 13 — the optional captures B22 / P9 `send-confirm`; Task 14 — the generator's WhatsApp case, `SEND_BUTTON_W4B`, `SEND_BUTTON_WA`; plan 11 Task 17 — `SendTap`.
- Produces: `WaManifest.roles.sendConfirm?: Locator`, `DerivedWaDriver.sendConfirm: UiSelectorChain | null`; generated `SEND_BUTTON_W4B_CONFIRM`, `SEND_BUTTON_WA_CONFIRM: UiSelectorChain` in the packages' `selectors.ts`; `SendTap` taps a registered confirmation once after Send.

The decision table row of `D-WA-SEND-ONE-TAP` ("the WhatsApp flow needs a second confirmation tap (driver data)") and
spec §13.2 rule 8: the confirmation is part of tapping Send, so it lives in `send-tap.ts` with its chain in the
package's generated `selectors.ts` under a `SEND_BUTTON_…` name (X10 covers it); it is recorded like every selector — the
optional capture `send-confirm` (B22 / P9) that Task 13 tells the owner to make under this condition. If it was not
made, record again (Task 13 Steps 2–5, answering B22 / P9 `yes`) before Step 1.

- [ ] **Step 1: Point at the confirmation and write the failing tests** — in each `manifest.json` add under `roles`
`"sendConfirm": { "screen": "send-confirm", "contentDesc": "<the approved label>" }` (or its `resourceId`, read from
`send-confirm.appium.xml`). Create `v2/services/phone/src/adapters/outbound/apps/send-tap.confirm.spec.ts`:

```ts
// v2/services/phone/src/adapters/outbound/apps/send-tap.confirm.spec.ts — Task 18 (D-WA-SEND-ONE-TAP = no): Send, then
// the recorded confirmation, each tapped once, both under the lease guard.
import { ok, type Result } from '@jeeta/kernel';
import type { LeaseGuard, UiDriver, UiElementRef, UiError, UiSelectorChain } from '@jeeta/contracts';
import { SEND_BUTTON_W4B, SEND_BUTTON_W4B_CONFIRM } from '../../../domain/apps/com.whatsapp.w4b/selectors';
import { SendTap } from './send-tap';

const guard: LeaseGuard = { token: 'boot:1', signal: new AbortController().signal, isCurrent: () => true };
function ui(found: ReadonlyArray<UiSelectorChain>): UiDriver & { tapped: string[] } {
  const tapped: string[] = [];
  return {
    backend: 'appium', tapped,
    ensureSession: () => Promise.resolve(ok(undefined)), endSession: () => Promise.resolve(), pageSource: () => Promise.resolve(ok('')),
    find(chain: UiSelectorChain): Promise<Result<UiElementRef, UiError>> {
      const i = found.indexOf(chain);
      return Promise.resolve(i < 0 ? { ok: false, error: { code: 'NOT_FOUND', message: 'absent' } } : ok({ backend: 'appium', handle: String(i), bounds: { x: 0, y: 0, w: 1, h: 1 } }));
    },
    setText: () => Promise.resolve(ok(undefined)), readText: () => Promise.resolve(ok('')),
    tap(el: UiElementRef) { tapped.push(el.handle); return Promise.resolve(ok(undefined)); },
    screenshotPng: () => Promise.resolve(ok(new Uint8Array())),
  };
}

describe('SendTap with a recorded confirmation (Task 18)', () => {
  it('taps Send, then the confirmation, once each', async () => {
    const u = ui([SEND_BUTTON_W4B, SEND_BUTTON_W4B_CONFIRM]);
    expect(await new SendTap().tapSend({ targetPackage: 'com.whatsapp.w4b', ui: u, guard, timeoutMs: 1_000 })).toEqual({ ok: true, value: undefined });
    expect(u.tapped).toEqual(['0', '1']);
  });
  it('a confirmation that never shows is an error after the Send tap (the runner settles UNCONFIRMED, never taps again)', async () => {
    const u = ui([SEND_BUTTON_W4B]);
    expect(await new SendTap().tapSend({ targetPackage: 'com.whatsapp.w4b', ui: u, guard, timeoutMs: 1_000 })).toMatchObject({ ok: false, error: { code: 'NOT_FOUND' } });
    expect(u.tapped).toEqual(['0']);
  });
});
```

and in `test/drivers/whatsapp-fixtures.spec.ts` add `confirm: SEND_BUTTON_W4B_CONFIRM` / `SEND_BUTTON_WA_CONFIRM` to
each `DRIVERS` entry (type `{ spec; send; confirm: UiSelectorChain }`, importing both constants from the packages'
`selectors.ts`) and, in "derives exactly the generated spec and the Send chain of selectors.ts", the line
`expect(derived.sendConfirm).toEqual(confirm);`.

- [ ] **Step 2: Run them and see them fail** — `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/adapters/outbound/apps test/drivers test/recorded/whatsapp`
from `v2/`; expected: FAIL — the strict manifest refuses the new pointer (`Unrecognized key: "sendConfirm"`) and
`SEND_BUTTON_W4B_CONFIRM` is not exported by `selectors.ts`.

- [ ] **Step 3: Implement**
  - `test/recorded/whatsapp/wa-manifest.ts`: replace

```ts
  /** Every recorded node that shows customer-controlled text (titles, previews, bubbles, contact name, about). */
  customerText: z.array(LocatorSchema),
});
```

    with

```ts
  /** Every recorded node that shows customer-controlled text (titles, previews, bubbles, contact name, about). */
  customerText: z.array(LocatorSchema),
  /** Task 18 (D-WA-SEND-ONE-TAP = no): the send confirmation's button (capture B22 / P9 `send-confirm`). */
  sendConfirm: LocatorSchema.optional(),
});
```

  - `test/recorded/whatsapp/derive-wa-spec.ts`: `export interface DerivedWaDriver { spec: WhatsAppDriverSpec; sendButton: UiSelectorChain }` →
    `export interface DerivedWaDriver { spec: WhatsAppDriverSpec; sendButton: UiSelectorChain; sendConfirm: UiSelectorChain | null }`, and the last line of `deriveWaSpec`
    `  return { spec, sendButton: chain('send', r.send) };` →
    `  return { spec, sendButton: chain('send', r.send), sendConfirm: r.sendConfirm === undefined ? null : chain('sendConfirm', r.sendConfirm) };`.
  - `test/recorded/generate-driver-data.spec.ts`, in the WhatsApp case: `    const { spec, sendButton } = deriveWaSpec(newest.manifest, waFiles(newest));` →
    `    const { spec, sendButton, sendConfirm } = deriveWaSpec(newest.manifest, waFiles(newest));`, and replace

```ts
      'selectors.ts': renderSelectorsModule(pkg, spec.versionName, sendButton, names),
    };
```

    with

```ts
      // Task 18 (D-WA-SEND-ONE-TAP = no): the recorded confirmation in the same selectors.ts, under a SEND_BUTTON_ name (X10)
      'selectors.ts': renderSelectorsModule(pkg, spec.versionName, sendButton, names)
        + (sendConfirm === null ? '' : `export const ${names.sendConst}_CONFIRM: UiSelectorChain = ${JSON.stringify(sendConfirm, null, 2)};\n`),
    };
```

  - Regenerate from `v2/`: `UPDATE_DRIVER_DATA=1 pnpm --filter @jeeta/phone exec jest --config jest.config.cjs test/recorded/generate-driver-data.spec.ts`
    (each WhatsApp `selectors.ts` now ends with its `SEND_BUTTON_…_CONFIRM` chain).
  - `src/adapters/outbound/apps/send-tap.ts`: replace

```ts
import { SEND_BUTTON_W4B, W4B_PACKAGE } from '../../../domain/apps/com.whatsapp.w4b/selectors';
import { SEND_BUTTON_WA, WA_PACKAGE } from '../../../domain/apps/com.whatsapp/selectors';
```

    with

```ts
import { SEND_BUTTON_W4B, SEND_BUTTON_W4B_CONFIRM, W4B_PACKAGE } from '../../../domain/apps/com.whatsapp.w4b/selectors';
import { SEND_BUTTON_WA, SEND_BUTTON_WA_CONFIRM, WA_PACKAGE } from '../../../domain/apps/com.whatsapp/selectors';
```

    then replace `export class SendTap implements SendTapPort {` with

```ts
/** Task 18 (D-WA-SEND-ONE-TAP = no): the recorded confirmation tapped once after Send, inside the one Send tap. */
const SEND_CONFIRMS: Readonly<Record<string, UiSelectorChain>> = { [W4B_PACKAGE]: SEND_BUTTON_W4B_CONFIRM, [WA_PACKAGE]: SEND_BUTTON_WA_CONFIRM };

export class SendTap implements SendTapPort {
```

    and in `tapSend` replace `    return input.ui.tap(button.value, input.guard);` with

```ts
    const tapped = await input.ui.tap(button.value, input.guard);
    const confirm = SEND_CONFIRMS[input.targetPackage];
    if (!tapped.ok || confirm === undefined) return tapped;
    const dialog = await input.ui.find(confirm, { timeoutMs: input.timeoutMs });   // D-WA-SEND-ONE-TAP = no (Task 18)
    return dialog.ok ? input.ui.tap(dialog.value, input.guard) : dialog;
```

  - `docs/v2/contracts.md` (D335): in §6.5(e)'s **Conditional** list of typing options, cut the sentence of the C13-15
    bullet that begins `Task 18 (` (and the bullet itself when Task 17 already took its other sentence) and add after the paragraph "The reply and read targets …" the sentence
    `WhatsApp send confirmation (plan 13 C13-15, applied by its Task 18: \`D-WA-SEND-ONE-TAP\` = \`no\`): \`send-tap.ts\`
    taps the package's recorded \`SEND_BUTTON_<APP>_CONFIRM\` chain (defined in the same \`selectors.ts\`, so plan 01c's X10
    detector covers it) once after the Send tap.` Run `pnpm contracts:check` from `v2/` (exit 0: no extracted block changed).

- [ ] **Step 4: Run them and see them pass** — `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src test/drivers test/recorded && pnpm exec tsc -b services/phone && pnpm arch:test`
from `v2/`; expected: green (`send-tap.confirm.spec.ts` `2 passed`; the fixture test still 14; the generator green);
the architecture lane passes (`SEND_BUTTON_*_CONFIRM` only in `selectors.ts` and `send-tap.ts`).

- [ ] **Step 5: Commit**

```bash
git add v2/services/phone/src v2/services/phone/test/drivers v2/services/phone/test/recorded v2/services/phone/test/fixtures docs/v2/contracts.md \
  && git commit -m "feat(v2-phone): tap WhatsApp's recorded send confirmation once, inside the one Send tap"
```

### Task 19: Contingency — WhatsApp takes fewer than 4,096 characters (`D-MAX-TEXT-WA` below `4096`, or `D13-WA-LINK-MAX-CHARS` recorded)

**Runs only when** `node tools/experiments-gate/check-whatsapp-experiments.mjs --recordings` prints `BRANCH D-MAX-TEXT-WA
<n>` with `n` below `4096`, or prints `BRANCH D13-WA-LINK-MAX-CHARS <m>` (Task 20's maximum-length case recorded what
`wa.me` carried, C13-16 — in that case this task runs after Task 20 and Task 20 is run again afterwards). The limit is the
smaller of the recorded numbers. Otherwise skip to Task 20.

**Files:**
- Modify: `docs/v2/contracts.md` (§4.1 `CHANNEL_IMPLEMENTATIONS` and its **Conditional** C13-14, D335), then regenerate with `pnpm contracts:extract`
- Test: `v2/services/phone/test/setup/wa-max-text.spec.ts`

**Interfaces:**
- Consumes: `CHANNEL_IMPLEMENTATIONS` from `@jeeta/contracts` (contracts §4.1); `docs/v2/device-experiments.md` (the newest recorded line of a key wins, as plan 12's `decisions.mjs` reads it, D337).
- Produces: `CHANNEL_IMPLEMENTATIONS['WHATSAPP/phone'].capabilities.maxTextLength` = the smaller of `D-MAX-TEXT-WA` and `D13-WA-LINK-MAX-CHARS` (the conversation's `TEXT_TOO_LONG` gate and the agent's reply budget follow it, contracts §4.1).

The decision table row of `D-MAX-TEXT-WA` ("below the registry maxTextLength … lowered by a Contract change"), spec §7.3
("WhatsApp 4.096 … cihaz deneyleri doğrularsa") and C13-16.

- [ ] **Step 1: Write the failing test** — `v2/services/phone/test/setup/wa-max-text.spec.ts`:

```ts
// v2/services/phone/test/setup/wa-max-text.spec.ts — Task 19: the registry's WhatsApp limit is the smaller of what
// experiment 5 measured (D-MAX-TEXT-WA) and what wa.me carried on the real app (D13-WA-LINK-MAX-CHARS, Task 20).
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { CHANNEL_IMPLEMENTATIONS } from '@jeeta/contracts';

/** The newest numeric decision line of `key` (an experiment run twice is pasted below the earlier block, D337). */
const newest = (doc: string, key: string): number | null => {
  const values = [...doc.matchAll(new RegExp('^- `' + key + '`: `(\\d+)`\\s*$', 'gm'))].map((m) => Number(m[1]));
  return values.at(-1) ?? null;
};

it('WHATSAPP maxTextLength equals the smaller recorded limit (C13-14, C13-16)', () => {
  const doc = readFileSync(join(__dirname, '..', '..', '..', '..', '..', 'docs', 'v2', 'device-experiments.md'), 'utf8');
  const limits = [newest(doc, 'D-MAX-TEXT-WA'), newest(doc, 'D13-WA-LINK-MAX-CHARS')].filter((n): n is number => n !== null && n > 0);
  expect(limits.length).toBeGreaterThan(0);
  expect(CHANNEL_IMPLEMENTATIONS['WHATSAPP/phone'].capabilities.maxTextLength).toBe(Math.min(...limits));
});
```

- [ ] **Step 2: Run it and see it fail** — `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs test/setup/wa-max-text.spec.ts`
from `v2/`; expected: FAIL with `Expected: <n>` / `Received: 4096`.

- [ ] **Step 3: Implement** — in `docs/v2/contracts.md` §4.1 (D335), in the `'WHATSAPP/phone'` entry of
`CHANNEL_IMPLEMENTATIONS`, `maxTextLength: 4_096` → `maxTextLength: <n>` (the smaller recorded number, with `_`
thousands separator if ≥ 1,000) and in the doc comment above it `WhatsApp 4,096` → `WhatsApp <n> (plan 13 Task 19)`;
in the **Conditional** list below the block, replace the C13-14 bullet (`plan 13 C13-14 (its Task 19, only when …`)
with the plain sentence `Applied (plan 13 C13-14, its Task 19, <date>): \`WHATSAPP.maxTextLength\` = <n>, the smaller of
\`D-MAX-TEXT-WA\` and \`D13-WA-LINK-MAX-CHARS\` recorded in docs/v2/device-experiments.md.` Run from `v2/`:
`pnpm contracts:extract && pnpm contracts:check` (expected: one file under `libs/contracts/src/channel/` rewritten, then
exit 0).

- [ ] **Step 4: Run it and see it pass** — from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs test/setup && pnpm -r --filter @jeeta/conversation --filter @jeeta/agent --filter @jeeta/phone test && pnpm exec tsc -b`
Expected: green. A test of plans 07/08 that fails on `4096` pinned the old number instead of reading
`CHANNEL_IMPLEMENTATIONS`: change that expectation to read the registry, nothing else.

- [ ] **Step 5: Commit**

```bash
git add docs/v2/contracts.md v2/libs/contracts/src v2/services/phone/test/setup/wa-max-text.spec.ts \
  && git commit -m "feat(v2-phone): lower WhatsApp's text limit to what the device accepts"
```

### Task 20: The fallback drill (experiment 8) on the real WhatsApp apps

**Files:**
- Create: `v2/services/phone/test/device/whatsapp-fallback-drill.device.spec.ts`
- Modify: `docs/v2/device-experiments.md` (experiment 8, the WhatsApp row)

**Interfaces:**
- Consumes: Task 15 — `whatsappFlowEntries`, `createFlowRegistry`; Task 3 — `waMeUrl`; plan 12 Task 23 — the device lane (`v2/services/phone/jest.device.config.cjs`, `pnpm --filter @jeeta/phone test:device`, D337; this spec reads `PHONE_TEST_BUSINESS` and `PHONE_TEST_PROBE`, contracts §6.5(i)); `CHANNEL_IMPLEMENTATIONS` from `@jeeta/contracts` (§4.1); plan 12 Task 23 — `v2/services/phone/test/device/support/device.ts`: `need(name: string): string` (a missing or empty variable fails, never skips), `versionOf(pkg: string): Promise<string>` (throws when the package is not installed) and plan 11 Task 41's emulator-lane helpers re-exported from `test/emulator/support/emulator.ts` (`APPIUM_SYSTEM_PORT`, `APPIUM_URL`, `SERIAL`, `adb`, `exec`, `grant`, `releaseAll`, `stopUiAutomator2`, `waitFor` used here; they read `PHONE_TEST_SERIAL`, `PHONE_TEST_APPIUM_URL`, `PHONE_TEST_ADB_BIN` and work against any device; `device.ts` reads no channel's variables, and this spec does not import plan 12's `support/instagram-drill.ts`); plan 11 Tasks 11, 14–21 — `memoryWorld`, `accountRow`, `deviceRow`, `intentRow`, `T`, `RingThreadKeyHasher`, `AppiumUiDriver`, `appiumConnector`, `RawAdbUiDriver`, `DumpsysNotificationSource`, `SendTap`, `IngestObservations`, `UiBackendManager`, `FlowRunner`, `FlowHooks`, `RunContext`, `ScriptedPermit`, `ScriptedHalt`, `journalSteps`, `createFlowIo`, `messagesOf`, `AppiumStatusProbe` (plan 05); plan 11 Task 4 — `dayMinuteOf`.
- Produces: experiment 8's WhatsApp result in `docs/v2/device-experiments.md`; the maximum-length result (spec §7.3), and `D13-WA-LINK-MAX-CHARS` when `wa.me` carried less (C13-16).

Spec §7.5 experiment 8 ("gönderim ortasında Appium öldürülünce, `TAP_INTENDED` öncesindeyse akışın ham adb ile
tamamlanması; sonrasındaysa `UNCONFIRMED` kapanması" — "önce emülatörde …, sonra plan 12 ve 13'te gerçek uygulamada"),
B4, Review Focus 1. Plan 11 Task 42 proved the runner on the fixture app; this repeats it with the recorded WhatsApp
drivers on the owner's phone. The probe app first writes to the business number through its own flow (the anchor the
reply answers, exactly the probe's production path), the business notification puts it in an in-memory ledger, then
WhatsApp Business answers while the uiautomator2 server is killed — after `READ_THREAD` (before the point of no return)
and after `TAP_INTENDED`. Everything stays between the owner's two accounts; the versions need not be validated yet
(the recipient is the paired probe). The mutation proof of plan 11 Task 42 Step 2 (a runner that re-runs after
`TAP_INTENDED` fails the drill) is **not** repeated here: on a real app it would send a real duplicate; plan 11's
emulator lane keeps proving it on every change. A third case sends the longest reply the channel allows (spec §7.3:
"WhatsApp 4.096 — cihaz deneyleri doğrularsa"; experiment 5 measured `setValue`, never the `wa.me` link): exactly
`maxTextLength` code points with Turkish letters, an emoji and a line feed, URL-encoded into the link. It first reads
back what the link put into the compose field; anything but the body byte for byte fails the case with the number of
code points the field held (C13-16).

- [ ] **Step 1: Write the failing test**

`v2/services/phone/test/device/whatsapp-fallback-drill.device.spec.ts`:

```ts
// v2/services/phone/test/device/whatsapp-fallback-drill.device.spec.ts — experiment 8 on the REAL WhatsApp apps (spec
// §7.5 "Yedek yol tatbikatı … sonra plan 12 ve 13'te gerçek uygulamada"; Review Focus 1). Runs only on the owner's
// phone in the device lane (Task 20), with jeeta-phone stopped: the probe app writes to the business number, then
// WhatsApp Business answers while the uiautomator2 server is killed — before TAP_INTENDED the same flow finishes on raw
// adb and sends exactly once; after TAP_INTENDED it settles UNCONFIRMED and nothing goes out. Every message goes between
// the owner's own two accounts (the paired probe), so the canary rule allows it on an unvalidated version.
import { RealSleeper } from '@jeeta/kernel';
import { CHANNEL_IMPLEMENTATIONS, type HopMark, type JournalStep, type PhonePackage } from '@jeeta/contracts';
import { RawAdbUiDriver } from '../../src/adapters/outbound/adb/raw-adb-ui-driver.adapter';
import { DumpsysNotificationSource } from '../../src/adapters/outbound/adb/dumpsys-notification-source.adapter';
import { AppiumUiDriver, appiumConnector } from '../../src/adapters/outbound/appium/appium-ui-driver.adapter';
import { SendTap } from '../../src/adapters/outbound/apps/send-tap';
import { RingThreadKeyHasher } from '../../src/adapters/outbound/crypto/thread-key-hasher.adapter';
import { AppiumStatusProbe } from '../../src/adapters/outbound/http/appium-status.adapter';
import type { AppFlow } from '../../src/application/flows/app-flow';
import { createFlowIo } from '../../src/application/flows/flow-io';
import { FlowRunner, type FlowHooks, type RunContext } from '../../src/application/flows/flow-runner';
import { IngestObservations } from '../../src/application/observations/ingest-observations';
import type { AppAccountRecord } from '../../src/application/ports/app-account.repository.port';
import type { DeviceRecord } from '../../src/application/ports/device.repository.port';
import type { ThreadRecord } from '../../src/application/ports/thread.repository.port';
import { UiBackendManager } from '../../src/application/ui/ui-backend-manager';
import { createFlowRegistry, whatsappFlowEntries } from '../../src/composition/flows';
import { waMeUrl } from '../../src/domain/apps/whatsapp/wa-labels';
import { messagesOf } from '../../src/domain/notifications/candidates';
import { dayMinuteOf } from '../../src/domain/observations/text';
import { ScriptedHalt, ScriptedPermit, journalSteps } from '../support/flow-rig';
import { memoryWorld } from '../support/memory-world';
import { accountRow, deviceRow, intentRow, T } from '../support/rows';
import {
  APPIUM_SYSTEM_PORT, APPIUM_URL, SERIAL, adb, exec, grant, need, releaseAll, stopUiAutomator2, versionOf, waitFor,
} from './support/device';

/** WhatsApp's own device-lane variables (contracts §6.5(i)), read through plan 12's `need`; each must be an E.164
 *  number, typed for this run only (never written to the repository, spec §10.6). */
const e164 = (name: string): string => {
  const v = need(name);
  if (!/^\+[1-9]\d{7,14}$/.test(v)) throw new Error(`device lane: ${name} must be the E.164 number of that account (spec §13.1: fail, never skip)`);
  return v;
};
const BUSINESS = e164('PHONE_TEST_BUSINESS');                 // WhatsApp Business (com.whatsapp.w4b) on this phone
const PROBE = e164('PHONE_TEST_PROBE');                       // WhatsApp (com.whatsapp) on this phone, the paired probe
const KEY_RING = `pk1:${Buffer.alloc(32, 7).toString('base64')}`;

async function drillRig(afterStep: (step: JournalStep, ctx: () => RunContext) => Promise<void>) {
  const w = memoryWorld(new Date().toISOString());
  const core = { ...w, hasher: new RingThreadKeyHasher(KEY_RING), hops: { publishHop: (_m: HopMark): void => undefined } };
  const zone = (await exec(['getprop', 'persist.sys.timezone'], null)).trim() || 'UTC';
  const flows = createFlowRegistry(whatsappFlowEntries({ today: () => dayMinuteOf(Date.now(), zone).day }));
  const flowOf = (pkg: PhonePackage): AppFlow => {
    const f = flows.get(pkg);
    if (f === null) throw new Error(`drill: no flow for ${pkg}`);
    return f;
  };
  const d = deviceRow({ serial: SERIAL });
  await w.devices.insertSeen(null as never, d);
  await w.devices.setMode(null as never, T, d.id, 'AUTO', 'drill', w.clock.wallNow());
  const device = (await w.devices.get(T, d.id)) as DeviceRecord;
  const business = accountRow(device.id, { packageName: 'com.whatsapp.w4b', identityValue: BUSINESS, role: 'BUSINESS', versionName: await versionOf('com.whatsapp.w4b') });
  const probe = accountRow(device.id, { packageName: 'com.whatsapp', identityValue: PROBE, role: 'PROBE', probeCounterpartId: business.id, versionName: await versionOf('com.whatsapp') });
  w.accounts.rows.push(business, probe);
  const ingest = new IngestObservations(core, { automationModeOf: () => Promise.resolve('AUTO') });

  const appium = new AppiumUiDriver(appiumConnector({ url: APPIUM_URL, systemPort: APPIUM_SYSTEM_PORT }), 10_000);
  const raw = new RawAdbUiDriver({ adb, dumpTimeoutMs: 20_000, callTimeoutMs: 20_000 });
  const ui = new UiBackendManager({ appium, raw, adb, appiumStatus: new AppiumStatusProbe(APPIUM_URL), clock: w.clock, callTimeoutMs: 20_000 });
  let current: RunContext | null = null;
  let armed = false;
  const hooks: FlowHooks = {
    onRestriction: () => Promise.resolve(), onUnknownDialog: () => Promise.resolve(), onSecurityDialog: () => undefined, onVersionChanged: () => Promise.resolve(),
    afterStep: (step) => (armed ? afterStep(step, () => current as RunContext) : Promise.resolve()),
  };
  const real = new SendTap();
  let taps = 0;
  const runner = new FlowRunner({
    core, ui, adb, permit: new ScriptedPermit(), halted: new ScriptedHalt(), ingest, sleeper: new RealSleeper(), riskGate: { accepted: () => true, lastReadAgeMs: () => 0 },
    sendTap: { tapSend: (input) => { taps++; return real.tapSend(input); } }, hooks, stepTimeoutMs: 15_000, callTimeoutMs: 20_000,
  });
  const run = async (account: AppAccountRecord, intentOver: Parameters<typeof intentRow>[0], thread: ThreadRecord | null) => {
    const g = grant(intentOver?.kind === 'PROBE_SEND' ? 'PROBE' : 'REPLY');
    const intent = intentRow({ appAccountId: account.id, state: 'RUNNING', leaseToken: g.token, startedAt: w.clock.wallNow(), ...intentOver });
    await w.intents.insert(null as never, intent);
    current = { intent, account, device, thread, flow: flowOf(account.packageName), grant: g, knownVersion: account.versionName, versionValidated: false, recipientIsPairedProbe: true, timeZone: zone };
    try { return { intentId: intent.id, outcome: await runner.run(current) }; } finally { g.release(); }
  };

  // 1. the probe writes to the business (the anchor the reply answers), through the probe app's own flow
  const anchor = `Yedek yol tatbikatı ${Date.now()}`;
  const sent = await run(probe, { kind: 'PROBE_SEND', priority: 'PROBE', turnId: null, threadId: null, replyToMessageKey: null, recipientValue: BUSINESS, text: anchor }, null);
  expect(sent.outcome).toMatchObject({ kind: 'settled', settlement: { state: 'SENT' } });
  // 2. the business app's notification puts it in the business ledger
  const source = new DumpsysNotificationSource({ adb, clock: w.clock });
  const w4b = flowOf('com.whatsapp.w4b');
  const record = await waitFor(async () => {
    const r = await source.poll(SERIAL, ['com.whatsapp'], 10_000);
    if (!r.ok) return null;
    return r.records.find((x) => x.packageName === 'com.whatsapp.w4b' && messagesOf(x).some((m) => m.text.includes(anchor))) ?? null;
  }, 'the business app\'s notification of the anchor', 60_000);
  const key = w4b.threadKeyOf(record);
  if (key === null || key === 'ignore') throw new Error('drill: the business notification has no thread key (Task 14\'s notification spec)');
  const ingested = await ingest.execute({
    account: business, key, source: 'NOTIFICATION', backlogBefore: new Date(0), timeZone: zone,
    messages: messagesOf(record).map((m) => ({ ...w4b.classifyMessage(m, record), timeMs: m.timeMs, day: null, minute: null, ordinalInMinute: null, senderLabel: null, notificationKey: record.key, notifPostedAt: new Date(record.postedAtMs) })),
  });
  const thread = (await w.threads.get(T, ingested.threadId ?? '')) as ThreadRecord;
  expect(thread).toMatchObject({ identityKind: 'PHONE_E164', identityValue: PROBE });
  const replyKey = `obs:${ingested.forwarded.at(-1) ?? ''}`;
  armed = true;

  return {
    w, ui, taps: () => taps,
    reply: async (text: string) => run(business, { kind: 'REPLY', priority: 'REPLY', threadId: thread.id, replyToMessageKey: replyKey, recipientValue: PROBE, text }, (await w.threads.get(T, thread.id)) as ThreadRecord),
    /** Our bubbles with this text (or matching `match`: a long one shows cut) in the business chat with the probe (read
     *  on raw adb after the flow). */
    async sentCount(text: string, match: (bubble: string) => boolean = (b) => b === text): Promise<number> {
      const g = grant('RECONCILE');
      try {
        await stopUiAutomator2(g);
        const io = createFlowIo({ serial: SERIAL, guard: g, adb, ui: () => raw, stepTimeoutMs: 15_000, callTimeoutMs: 20_000 });
        expect((await io.openUrl(waMeUrl(PROBE, null), 'com.whatsapp.w4b')).ok).toBe(true);
        expect(await raw.ensureSession(SERIAL)).toMatchObject({ ok: true });
        const page = await raw.pageSource();
        await exec(['input', 'keyevent', 'KEYCODE_HOME'], g);
        return page.ok ? (w4b.parseThread(page.value)?.bubbles ?? []).filter((b) => b.direction === 'OUTBOUND' && match(b.text)).length : -1;
      } finally {
        g.release();
      }
    },
    /** Opens the business chat with `text` as its wa.me draft, reads the compose field back on raw adb, empties it and
     *  returns what it held (null: the link did not open or the field was not found). Spec §7.3, C13-16. */
    async composerHolds(text: string): Promise<string | null> {
      const g = grant('RECONCILE');
      try {
        await stopUiAutomator2(g);
        const io = createFlowIo({ serial: SERIAL, guard: g, adb, ui: () => raw, stepTimeoutMs: 15_000, callTimeoutMs: 20_000 });
        if (!(await io.openUrl(waMeUrl(PROBE, text), 'com.whatsapp.w4b')).ok) return null;
        expect(await raw.ensureSession(SERIAL)).toMatchObject({ ok: true });
        const field = await raw.find(w4b.data.selectors['composeField'] ?? [], { timeoutMs: 15_000 });
        if (!field.ok) return null;
        const held = await raw.readText(field.value);
        expect(await raw.setText(field.value, '', g)).toMatchObject({ ok: true });
        await exec(['input', 'keyevent', 'KEYCODE_HOME'], g);
        return held.ok ? held.value : null;
      } finally {
        g.release();
      }
    },
    /** Empties the business chat's compose field (a reply interrupted after TAP_INTENDED leaves its pre-filled text).
     *  On raw adb, like sentCount: the uiautomator2 server stopped first, the raw session set before the first read. */
    async clearDraft(): Promise<void> {
      const g = grant('RECONCILE');
      try {
        await stopUiAutomator2(g);
        const io = createFlowIo({ serial: SERIAL, guard: g, adb, ui: () => raw, stepTimeoutMs: 15_000, callTimeoutMs: 20_000 });
        expect((await io.openUrl(waMeUrl(PROBE, null), 'com.whatsapp.w4b')).ok).toBe(true);
        expect(await raw.ensureSession(SERIAL)).toMatchObject({ ok: true });
        const field = await raw.find(w4b.data.selectors['composeField'] ?? [], { timeoutMs: 15_000 });
        if (!field.ok) throw new Error(`drill: the business compose field was not found (${field.error.code}); empty it by hand`);
        expect(await raw.setText(field.value, '', g)).toMatchObject({ ok: true });
        await exec(['input', 'keyevent', 'KEYCODE_HOME'], g);
      } finally {
        g.release();
      }
    },
  };
}

describe('experiment 8 on WhatsApp — the fallback drill on the real apps (spec §7.5, Review Focus 1)', () => {
  afterEach(() => { releaseAll(); });

  it('Appium dies before TAP_INTENDED: the reply finishes on raw adb and goes out exactly once', async () => {
    const rig = await drillRig(async (step, ctx) => { if (step === 'READ_THREAD') await stopUiAutomator2(ctx().grant); });
    const text = `Yedek yol: tek gönderim 🚚 ${Date.now()}`;
    const { intentId, outcome } = await rig.reply(text);
    expect(outcome).toMatchObject({ kind: 'settled', settlement: { state: 'SENT' } });
    expect(rig.ui.state()).toBe('raw-adb');
    expect(rig.taps()).toBe(2);                                          // the anchor's tap and this reply's one tap
    expect(journalSteps(rig.w, intentId)).toEqual(expect.arrayContaining(['READ_THREAD', 'TAP_INTENDED', 'TAP_DONE', 'VERIFY_BUBBLE']));
    expect(await rig.sentCount(text)).toBe(1);
  }, 600_000);

  it('Appium dies after TAP_INTENDED: UNCONFIRMED, nothing went out, and the intent is never run again', async () => {
    const rig = await drillRig(async (step, ctx) => { if (step === 'TAP_INTENDED') await stopUiAutomator2(ctx().grant); });
    const text = `Yedek yol: dokunuş sonrası ${Date.now()}`;
    try {
      const { intentId, outcome } = await rig.reply(text);
      expect(outcome).toMatchObject({ kind: 'settled', settlement: { state: 'UNCONFIRMED', outcomeCode: 'INTERRUPTED_AFTER_TAP' } });
      expect(rig.taps()).toBe(2);                                        // the anchor's tap and the one attempt, which found no session
      expect((await rig.w.intents.get(T, intentId))?.state).toBe('UNCONFIRMED');
      expect(await rig.sentCount(text)).toBe(0);
    } finally {
      await rig.clearDraft();
    }
  }, 600_000);

  it('the longest reply the channel allows (Turkish letters, an emoji, a line feed) arrives through wa.me byte for byte and goes out once (spec §7.3)', async () => {
    const rig = await drillRig(async () => undefined);
    const max = CHANNEL_IMPLEMENTATIONS['WHATSAPP/phone'].capabilities.maxTextLength;
    const head = `Uzun yanıt ${Date.now()} — şçğüöı 🚚\n`;
    const filler = 'Siparişiniz yarın öğlene doğru kargoya verilecek; teşekkür ederiz. ';
    let text = head;
    while ([...text].length < max) text += filler;
    text = [...text].slice(0, max).join('');
    expect([...text].length).toBe(max);
    const held = await rig.composerHolds(text);
    if (held !== text) {
      throw new Error(`wa.me held ${held === null ? 0 : [...held].length} of ${max} code points${held !== null && text.startsWith(held) ? ' (a prefix)' : ''}: record D13-WA-LINK-MAX-CHARS (Task 20 Step 4)`);
    }
    const { outcome } = await rig.reply(text);
    expect(outcome).toMatchObject({ kind: 'settled', settlement: { state: 'SENT' } });
    expect(await rig.sentCount(text, (b) => b === text || b.startsWith(head.trim()))).toBe(1);
  }, 900_000);
});
```

- [ ] **Step 2: Run it and see it fail (anywhere without the phone)**

Run from `v2/`: `pnpm --filter @jeeta/phone exec tsc -p tsconfig.json --noEmit && pnpm --filter @jeeta/phone test:device`
Expected: the type-check exits 0; the lane FAILS with `emulator lane: PHONE_TEST_SERIAL must be set (spec §13.1: fail,
never skip)` — the device lane refuses to pretend. The unit lane does not pick the file up (`pnpm --filter @jeeta/phone
test` unchanged).

- [ ] **Step 3: Implement** — nothing to implement: the drill exercises Tasks 9 and 15 on plan 11's runner. Prepare the
phone (owner): both apps on their chat lists, no draft left in the business chat with the probe, the screen unlocked.

- [ ] **Step 4: Run it on the owner's phone and see it pass (owner, on the machine)**

From `v2/` in the repository checkout on the machine (dev dependencies installed with `pnpm install`):

```bash
sudo systemctl stop jeeta-phone                  # P1 "phone service down" pages; acknowledge it
PHONE_TEST_SERIAL=<the phone's serial from `adb devices`> \
PHONE_TEST_APPIUM_URL=http://127.0.0.1:4723 \
PHONE_TEST_ADB_BIN=/opt/jeeta-phone/android-sdk/platform-tools/adb \
PHONE_TEST_BUSINESS=<business number, +E.164> PHONE_TEST_PROBE=<probe number, +E.164> \
  pnpm --filter @jeeta/phone test:device -- whatsapp-fallback-drill
sudo systemctl start jeeta-phone
```

Expected: `Tests: 3 passed, 3 total` (each case takes 2–8 minutes). On the phone afterwards: the business chat with the
probe holds the anchors, exactly one bubble "Yedek yol: tek gönderim 🚚 …", **no** bubble "Yedek yol: dokunuş
sonrası …", exactly one long bubble "Uzun yanıt …" (cut on screen with "Read more") and an empty compose field. If the
third case fails with `wa.me held <m> of <n> code points (a prefix)`: append under the section "Plan 13 — WhatsApp
recordings" of `docs/v2/device-experiments.md` the line `- \`D13-WA-LINK-MAX-CHARS\`: \`<m>\`` (C13-16), run Task 19
(its condition now holds), then this step again; a failure without "(a prefix)" means the link altered the text: record
it as a Concern and run the third case again only after Task 17 (`D-WA-LINK-TEXT-EXACT`). A failure in the first case on `ui.state()` (`appium` instead of `raw-adb`)
means the session survived the kill — run again; a failure on the bubble counts is a defect: stop and report it.

Record in `docs/v2/device-experiments.md` under experiment 8 a row:
`| WhatsApp Business <versionName> on the owner's phone, <date> | before TAP_INTENDED: SENT once on raw adb | after TAP_INTENDED: UNCONFIRMED{INTERRUPTED_AFTER_TAP}, nothing sent | plan 13 Task 20 |`
(the same columns as plan 11's emulator row), and under "Plan 13 — WhatsApp recordings" the line `Maximum-length reply
through wa.me (spec §7.3): <n> code points held byte for byte and sent once, <date>.`

- [ ] **Step 5: Commit**

Run from the repository root:

```bash
git add v2/services/phone/test/device/whatsapp-fallback-drill.device.spec.ts docs/v2/device-experiments.md \
  && git commit -m "test(v2-phone): the fallback drill (experiment 8) on the real WhatsApp apps"
```

### Task 21: The board's canary control, the WhatsApp accounts, the live probe and the canary (experiment 7) on the real apps

**Files:**
- Modify: `v2/console/src/board/panels.tsx` (plan 04)
- Test: `v2/console/src/board/canary.test.tsx`
- Modify: `docs/v2/device-experiments.md` (experiment 7, the WhatsApp rows)

**Interfaces:**
- Consumes: plan 04 — `ProbesPanel` in `panels.tsx` (`api.call(subject, input, schema)`, `action.run(key, fn)`, `PROBE_KIND_LABEL`, `formatClock`, `Button`), `BoardScreen`, `type BoardApi`, the fixtures `T0`, `activeSession`, `healthSnapshot`, `probeStatusView` (`src/test/fixtures.ts`), `EMPTY_LIVE_STATE`, `type LiveState` (`src/stream/live-store.ts`); `v2.monitor.cmd.run-probe` (`MonRunProbeRequest { kind, depth, count }`, contracts §6.6(f): `count > 1` schedules `CANARY` runs `CANARY_SPACING_MS` apart); plan 11 Task 35 — `jeeta-phone account add|list`; plan 11 Task 31 — the canary bookkeeping and `validate-app-version` (`PHONE_CANARY_NOT_PASSED` until ≥ 99 % of the required turns passed with zero wrong sends); plan 11 Task 38 — the Telefon screen's "Sürümü doğrula" (`fixturesRefOf(pkg, version)`); Task 12 — the WHATSAPP probe; Task 13 — the recorded `versionName`s.
- Produces: the board's canary buttons (C13-12, D336; built by this plan alone, next to plan 12's per-account "Kanarya turlarını başlat" on the Telefon screen, which serves WhatsApp accounts too); WhatsApp Business validated for its recorded version with `fixturesRef = v2/services/phone/test/fixtures/com.whatsapp.w4b/<versionName>/`; experiment 7's WhatsApp result.

Spec §7.5 "Sürüm kapısı" (100 probe turns ≥ 3 min apart for the first version, 20 for later ones; ≥ 99 % success and
zero wrong sends; validated when the canary passes **and** the sanitised test data are added; the probe app
revalidates itself after 20 turns), experiment 7 ("kanarya … plan 12 ve 13'ün kabul testidir"), §9.1 (the WhatsApp
probe: transport every 30 min, full twice a day), §7.8 (the console starts what the owner must do by hand); contracts
§7.3 "Pano" (C13-12, D336). Plan 12 builds no board button — its canary control is the per-account button on the
Telefon screen — so this task builds the board's buttons unconditionally.

- [ ] **Step 1: Write the failing test**

`v2/console/src/board/canary.test.tsx`:

```tsx
// v2/console/src/board/canary.test.tsx — plan 13 C13-12: the board starts a phone channel's canary (spec §7.5 "Sürüm
// kapısı": 100 probe turns for a first version, 20 for every later one, 3 minutes apart).
import { describe, expect, it } from 'vitest';
import { render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { EMPTY_LIVE_STATE, type LiveState } from '../stream/live-store';
import { T0, activeSession, healthSnapshot, probeStatusView } from '../test/fixtures';
import { BoardScreen, type BoardApi } from './BoardScreen';

const RUN_ID = '01900000-0000-7000-8000-00000000a001';
function live(probes: ReturnType<typeof probeStatusView>[]): LiveState {
  const health = healthSnapshot({ probes });
  return { ...EMPTY_LIVE_STATE, bootId: 'kq1', health: { at: health.at, value: health }, healthReceivedAtMs: 1 };
}

describe('the canary control on the board (C13-12)', () => {
  it('a WhatsApp transport probe offers 20 and 100 canary turns and sends exactly that count', async () => {
    const user = userEvent.setup();
    const calls: Array<{ subject: string; input: Record<string, unknown> }> = [];
    const api = {
      call: async (subject: string, input: Record<string, unknown>, schema: { parse(v: unknown): unknown }) => {
        calls.push({ subject, input });
        return schema.parse({ runIds: Array.from({ length: Number(input['count']) }, () => RUN_ID), firstStartsAt: T0 });
      },
    } as unknown as BoardApi;
    render(<BoardScreen live={live([probeStatusView(), probeStatusView({ kind: 'WHATSAPP', depth: 'transport' }), probeStatusView({ kind: 'WHATSAPP', depth: 'full' })])}
      stream={{ kind: 'live' }} session={activeSession(Date.parse(T0) + 600_000)} api={api} />);
    expect(screen.getAllByRole('button', { name: /^Kanarya/ }).map((b) => b.textContent)).toEqual(['Kanarya: 20 tur', 'Kanarya: 100 tur']);
    await user.click(screen.getByRole('button', { name: 'Kanarya: 100 tur' }));
    expect(await screen.findByText('WhatsApp kanaryası başladı: 100 tur, 3 dakika arayla; ilki 15:00:00.')).toBeInTheDocument();
    expect(calls).toEqual([{ subject: 'v2.monitor.cmd.run-probe', input: { kind: 'WHATSAPP', depth: 'transport', count: 100 } }]);
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run from `v2/`: `pnpm --filter @jeeta/console exec vitest run src/board/canary.test.tsx`
Expected: FAIL with `expected [] to deeply equal [ 'Kanarya: 20 tur', 'Kanarya: 100 tur' ]`.

- [ ] **Step 3: Implement**

`v2/console/src/board/panels.tsx` — two edits:

1. Before `export function ProbesPanel(` add:

```tsx
/** Spec §7.5 "Sürüm kapısı": 100 probe turns validate a business app's first version, 20 every later one (contracts
 *  §6.6(f) run-probe count, CANARY trigger, CANARY_SPACING_MS apart). Plan 13 C13-12. */
const CANARY_TURNS = [20, 100] as const;

```

2. In `ProbesPanel`, replace the last cell of a probe row

```tsx
                <TD>
                  <Button size="sm" variant="outline" disabled={locked || !p.configured || p.pausedReason !== null} loading={action.busy === key}
                    onClick={() => void action.run(key, async () => {
                      const r = await api.call('v2.monitor.cmd.run-probe', { kind: p.kind, depth: p.depth, count: 1 }, RPC['v2.monitor.cmd.run-probe'].response);
                      return { tone: 'success', text: `${name} probu başlatıldı: ${formatClock(r.firstStartsAt)}.` };
                    })}>
                    Şimdi çalıştır
                  </Button>
                </TD>
```

   with

```tsx
                <TD>
                  <div className="flex flex-wrap gap-1">
                    <Button size="sm" variant="outline" disabled={locked || !p.configured || p.pausedReason !== null} loading={action.busy === key}
                      onClick={() => void action.run(key, async () => {
                        const r = await api.call('v2.monitor.cmd.run-probe', { kind: p.kind, depth: p.depth, count: 1 }, RPC['v2.monitor.cmd.run-probe'].response);
                        return { tone: 'success', text: `${name} probu başlatıldı: ${formatClock(r.firstStartsAt)}.` };
                      })}>
                      Şimdi çalıştır
                    </Button>
                    {p.kind !== 'EMAIL' && p.depth === 'transport' && CANARY_TURNS.map((n) => (
                      <Button key={n} size="sm" variant="ghost" disabled={locked || !p.configured || p.pausedReason !== null} loading={action.busy === `${key}:canary:${n}`}
                        onClick={() => void action.run(`${key}:canary:${n}`, async () => {
                          const r = await api.call('v2.monitor.cmd.run-probe', { kind: p.kind, depth: 'transport', count: n }, RPC['v2.monitor.cmd.run-probe'].response);
                          return { tone: 'success', text: `${PROBE_KIND_LABEL[p.kind]} kanaryası başladı: ${r.runIds.length} tur, 3 dakika arayla; ilki ${formatClock(r.firstStartsAt)}.` };
                        })}>
                        {`Kanarya: ${n} tur`}
                      </Button>
                    ))}
                  </div>
                </TD>
```

- [ ] **Step 4: Run it and see it pass**

Run from `v2/`: `pnpm --filter @jeeta/console typecheck && pnpm --filter @jeeta/console exec vitest run src/board && pnpm --filter @jeeta/console test`
Expected: the type-check exits 0; `canary.test.tsx` `1 passed` and plan 04's `BoardScreen.test.tsx` unchanged and green
(its probe is EMAIL); the whole console suite green.

- [ ] **Step 5: Commit**

Run from the repository root:

```bash
git add v2/console/src/board/panels.tsx v2/console/src/board/canary.test.tsx \
  && git commit -m "feat(v2-console): start a phone channel's canary from the board"
```

- [ ] **Step 6: Deploy, register the accounts, see the probe pass (owner)**

Tag the branch head as the next release candidate and deploy it as in Task 13 (`sudo /opt/jeeta/bin/update.sh
jeeta2-<next version>-rc.<n>`). On the machine:

```bash
sudo -u jeeta-phone jeeta-phone account add --package com.whatsapp.w4b --identity <business number, +E.164> --display-name "WhatsApp Business"
sudo -u jeeta-phone jeeta-phone account add --package com.whatsapp --identity <probe number, +E.164> --display-name "WhatsApp prob" --pair <the id the first command printed>
sudo -u jeeta-phone jeeta-phone account list
```

Expected: `registered <id>` twice, then two lines (BUSINESS and PROBE, the probe `paired <business id>`). Skip the second
`account add` when Task 16 ran. In the console's Kurulum, turn the AI on for the WhatsApp business account (plan 09's
account AI switch) and check that the knowledge document carrying the full probe's answer is present (plan 09). On the
board, the WhatsApp probe rows leave `NOT_CONFIGURED` within `TARGETS_REFRESH_MS` (60 s); press "Şimdi çalıştır" on
"WhatsApp (taşıma)". Expected within 3 minutes: the run `PASSED`, the hop timeline from `monitor.probe-sent` to
`monitor.probe-reply-seen`; on the phone, the probe chat shows the probe text with its `PRB:` token and the business
answer with the acknowledgement. Then "Şimdi çalıştır" on "WhatsApp (tam)": `PASSED` with the answer containing the
expected token. A `FAILED` run names its class and code on the board; `PROBE_SIDE` points at the probe app (Task 22's
runbook, "Probe failures"), `SYSTEM_SIDE` at the business path.

- [ ] **Step 7: The canary (experiment 7) and the validation (owner)**

On the board press "Kanarya: 100 tur" on "WhatsApp (taşıma)" (a first version; "Kanarya: 20 tur" after a later app
update). Expected: "WhatsApp kanaryası başladı: 100 tur, 3 dakika arayla; …"; the runs take about five hours; the
Telefon screen's "Uygulama hesapları" shows the counted turns of the business version rising. When the canary is
complete with ≥ 99 % success and zero wrong sends, press "Sürümü doğrula" on the WhatsApp Business row (step-up). Expected:
"<versionName> sürümü doğrulandı."; the row's mode leaves canary; `PHONE_CANARY_NOT_PASSED` instead means the criterion
is not met yet — read the failed runs on the board before running more. The probe app needs no button: it revalidates
itself after 20 passing turns. Record in `docs/v2/device-experiments.md` under experiment 7:
`| WhatsApp Business <versionName> / WhatsApp <versionName>, <dates> | <passed>/<total> turns, wrong sends 0 | validated <date>, fixturesRef v2/services/phone/test/fixtures/com.whatsapp.w4b/<versionName>/ | plan 13 Task 21 |`.

- [ ] **Step 8: Commit the record**

```bash
git add docs/v2/device-experiments.md && git commit -m "docs(v2-phone): the WhatsApp canary (experiment 7) passed and the version validated"
```

### Task 22: The owner's runbook and the manual checks of WhatsApp

**Files:**
- Create: `v2/docs/runbooks/whatsapp.md`
- Test: the owner's manual checks of the runbook's §7 (no automated test can use a real customer; spec §13.1)

**Interfaces:**
- Consumes: Tasks 13–21 (the commands, buttons and screens the runbook names); plan 05 `v2/docs/runbooks/phone-setup.md`, plan 11 `v2/docs/runbooks/phone-messaging.md`.
- Produces: `v2/docs/runbooks/whatsapp.md`; the manual check results in the task report.

Spec §12.8 (runbooks), §7.5, §9.1, B4, PLAN-RULES 12 (what cannot be verified without the real phone is checked by the
owner, step by step).

- [ ] **Step 1: The failing check** — `ls v2/docs/runbooks/whatsapp.md` from the repository root; expected:
`No such file or directory`.

- [ ] **Step 2: Write the runbook** — `v2/docs/runbooks/whatsapp.md`:

````markdown
# WhatsApp on the phone — owner's runbook (plan 13)

This runbook covers what plan 13 added on top of `phone-setup.md` (plan 05) and `phone-messaging.md` (plan 11): the
WhatsApp Business channel, its probe on WhatsApp, recording a new app version, the drill and the checks. Every command
runs on the machine; every `jeeta-phone …` command runs as the service user, `sudo -u jeeta-phone jeeta-phone …` (the
wrapper loads the service's environment but does not switch user; only `jeeta-phone` may read it, the experiments
directory `/var/lib/jeeta-phone/experiments` and the Appium TCP port). Numbers are typed on the machine only — never into
a file under the repository.

## 1. What runs

- **WhatsApp Business** (`com.whatsapp.w4b`, the business number) is the channel. Customer messages are read from the
  notification dump every second; replies are sent by opening `wa.me/<number>?text=<reply>` in WhatsApp Business,
  checking the number (header or contact info), then tapping Send once. Every send keeps a screenshot of the chat and
  the page source for 30 days (Telefon → Günlük).
- **WhatsApp** (`com.whatsapp`, the second SIM) is the probe. Every 30 minutes it writes a short test to the business
  number and waits for the automatic answer; twice a day it asks the full question. The board's "Problar" shows both.
- A new WhatsApp Business version is **canary** until validated: the channel answers only the probe, customer replies
  are refused and the operator answers on the phone.

## 2. Accounts

```bash
sudo -u jeeta-phone jeeta-phone account list
sudo -u jeeta-phone jeeta-phone account add --package com.whatsapp.w4b --identity <business +E.164> --display-name "WhatsApp Business"
sudo -u jeeta-phone jeeta-phone account add --package com.whatsapp --identity <probe +E.164> --display-name "WhatsApp prob" --pair <business account id>
sudo -u jeeta-phone jeeta-phone account remove <account id>
```

Remove the probe account to stop the WhatsApp probe (it becomes `NOT_CONFIGURED`, no alarm).

WhatsApp Business's own greeting and away messages stay off (Business tools; `jeeta-phone doctor` asks for it): an
automatic message of the app itself would be a foreign echo that pauses the conversation (spec §7.5).

If `docs/v2/device-experiments.md` records `D13-WA-CONTACT-INFO-NUMBER`: `no`, the phone's contact-info screen shows no
number for a saved contact: replies to saved contacts fail (`RECIPIENT_MISMATCH`, nothing sent) and their messages wait
for you in "insan bekliyor". Answer them on the phone; unsaved contacts (the chat header shows the number) are answered
as usual.

## 3. When WhatsApp updates (weekly supervised window)

Auto-update stays off. In the weekly window: update WhatsApp Business (or WhatsApp) from the Play Store, then on the
board the channel shows canary (business) or the WhatsApp probe `unknown` (probe app).

1. Record the new version: plan 13 Task 13 (its "Before the session" list, then Steps 2–5) for the updated package
   only — `rec-wa business` for WhatsApp Business, `rec-wa probe` for WhatsApp:

   ```bash
   sudo -u jeeta-phone env EXP_SERIAL=<serial> PATH=/opt/jeeta-phone/node/bin:/usr/bin:/bin \
     EXP_BUSINESS_WA_DIGITS=<business number> EXP_PROBE_WA_DIGITS=<probe number> \
     node /tmp/jeeta-phone-experiments/dist/run.js rec-wa business
   ```

   The service is stopped meanwhile: the "phone service down" P1 page and the "unmarked probe message" alarm are
   expected — acknowledge them; start the service again as soon as the recorder is done, so customers are not left
   unanswered.
2. Point the new `manifest.json` at the recorded nodes and generate (plan 13 Task 14 Step 3:
   `UPDATE_DRIVER_DATA=1 pnpm --filter @jeeta/phone exec jest --config jest.config.cjs test/recorded/generate-driver-data.spec.ts`;
   the fixture test must be green), open a pull request, deploy.
3. WhatsApp Business: "Kanarya: 20 tur" on "WhatsApp (taşıma)", then "Sürümü doğrula". WhatsApp (probe): nothing —
   it revalidates itself after 20 passing turns.

Never edit a generated `driver-spec.generated.ts` or a `selectors.ts` chain by hand.

## 4. The fallback drill

Run after every WhatsApp Business update and every phone-service release that touches `flows/`:
plan 13 Task 20 Step 4 (stop the service, run the device lane with the two numbers, start the service). Three passing
cases, exactly one "Yedek yol: tek gönderim" bubble and exactly one long "Uzun yanıt" bubble on the phone are the pass;
a "wa.me held … (a prefix)" failure means the app now carries less than the channel's limit: Task 20 Step 4 says what
to record.

## 5. Probe failures

| Board says | Meaning | Do |
|---|---|---|
| `PROBE_SIDE PROBE_ACCOUNT_UNAVAILABLE` | the probe account is missing, logged out or its version not validated | open WhatsApp (probe) on the phone; check `account list` |
| `PROBE_SIDE PROBE_SEND_FAILED` | the probe could not send (its own flow failed or the send stayed unconfirmed) | Telefon → Günlük, the probe intent's last step and screenshot |
| `PROBE_SIDE PROBE_INTERNAL` | no marker key or the risk acceptance is missing | Kurulum: risk acceptance; monitor logs |
| `SYSTEM_SIDE DEVICE_UNAVAILABLE` | the phone service or the device did not run the probe (paused, unplugged, stuck) | Telefon screen: device state, mode |
| `SYSTEM_SIDE INBOUND_NOT_SEEN` | the probe sent, WhatsApp Business never showed it | is the business app logged in, its notifications on, the chat not muted? |
| `SYSTEM_SIDE NO_REPLY` / `WRONG_CONTENT` | seen, but no or a wrong answer | Konuşmalar: the turn's reason (AI off, handoff, LLM down) |
| `DEFERRED` | the phone was busy with customers for the whole window | nothing; it reruns |

Two `SYSTEM_SIDE` runs in a row page P1; `PROBE_SIDE` pages P2 ("gözetim kör").

## 6. Restriction, logout, dialogs

A WhatsApp restriction halts the channel for at least 24 hours with a P1. Read the evidence, fix it on the phone by
hand, then lift the halt from the Telefon screen ("Kipi değiştir", reason ≥ 10 characters) after the minimum time. A
message a customer writes ("Your account is restricted …") never halts anything: only the app's own screen does.

A WhatsApp Business that lost its session (logged out) is found by the probe, within 65 minutes (spec B2): the probe's
messages are no longer seen, two failed transport runs in a row turn "WhatsApp (taşıma)" red and page P1. No logged-out
screen of WhatsApp is recorded (recording one means logging the business account out), so nothing recognises it
sooner for certain; the 30-minute login check may also mark the app logged out (Telefon screen) after two checks that
end on an unknown screen. Log the app in again on the phone by hand; the next probe run turns green.

## 7. Owner's manual checks (once after Task 21, then after every WhatsApp Business update)

Use your own personal phone as the "customer" (a number that is yours, not the probe's).

1. **Inbound ≤ 5 s:** send 10 short messages one by one; for each, Konuşmalar → the turn's hop timeline shows
   `phone.im-inbound-observed` within 5 s of the message's time for at least 5 of the 10.
2. **One reply, right person, evidence:** with the AI on, the personal phone receives exactly one reply per message;
   Telefon → Günlük shows the ten steps with `VERIFY_RECIPIENT` OK and a screenshot cropped to the chat.
3. **Saved contact (weak → strong):** save the personal number on the business phone as "Deneme Kişi"; send a message.
   The conversation first shows the contact as unverified and human-only; within 5 minutes (the sweep) the number is
   read from the contact info, the contact becomes verified, and the next message gets the AI reply.
4. **Two people, one name:** save a second number of yours under the same name; write from the second; the reply goes
   to the second only (the journal's `READ_CONTACT_INFO` row on the first send to it).
5. **A message is not a restriction:** send "Your account is restricted right now"; the channel stays automatic and the
   message is answered or handed off as usual.
6. **Muted chat:** mute the personal chat in WhatsApp Business; within 5 minutes the board shows the WhatsApp app
   muted (alarm); unmute; it clears within 5 minutes.
7. **Group:** add the business number to a group with the personal phone and write there; no reply is sent, the
   message is logged as a group.
8. **Global stop:** press the global stop on the board, write from the personal phone; no reply goes out; release it.
9. **Probe for 24 hours:** the board's WhatsApp (taşıma) shows a pass every 30 minutes and WhatsApp (tam) twice a day.

The logout and restriction screens are never provoked on purpose (that would put the business account at risk): a
restriction is detected by WhatsApp's documented texts (unverified until it happens), a logout by the probe within 65
minutes (spec B2) — not within 35 minutes as for Instagram.
````

- [ ] **Step 3: The owner runs §7's nine checks** (with the deployed release candidate of Task 21 and the validated
version) and the executor writes each result into the task report: pass, or what was seen. A failed check 2, 3 or 4 is
a stop: pause the business account (Telefon → "Kipi değiştir" → yalnız insan) and report it.

- [ ] **Step 4: Check the runbook against the repository** — from `v2/`: `pnpm scan:test-data && grep -c "sudo -u jeeta-phone jeeta-phone" docs/runbooks/whatsapp.md && grep -cE "^jeeta-phone " docs/runbooks/whatsapp.md`
Expected: the scan exits 0 (the runbook holds no number); a count above `3`; then `0` (no `jeeta-phone` command line
without `sudo -u jeeta-phone`: the wrapper does not switch user). And `grep -c "rec-wa business" docs/runbooks/whatsapp.md`
prints `1`, `grep -c "jeeta-phone record\|derive-driver" docs/runbooks/whatsapp.md` prints `0`.

- [ ] **Step 5: Commit**

```bash
git add v2/docs/runbooks/whatsapp.md && git commit -m "docs(v2-phone): the owner's WhatsApp runbook and manual checks"
```

### Task 23: Verification — the plan's goal end to end

**Files:** none new.

**Interfaces:**
- Consumes: every task of this plan.
- Produces: a green branch `feat/v2-13-whatsapp` and its pull request.

- [ ] **Step 1: Every lane from a clean install**

Run from `v2/`:

```bash
pnpm install --frozen-lockfile
pnpm contracts:check
pnpm exec tsc -b
pnpm lint
pnpm arch && pnpm arch:test
pnpm scan:test-data
pnpm --filter @jeeta/test-kit test
pnpm --filter @jeeta/phone-experiments test
pnpm --filter @jeeta/phone test
pnpm --filter @jeeta/phone test:contract
pnpm --filter @jeeta/monitor test
pnpm --filter @jeeta/console typecheck && pnpm --filter @jeeta/console test
node tools/experiments-gate/check-whatsapp-experiments.mjs --recordings
```

Expected: every command exits 0. In the experiments lane: `sanitise-fixture.numbers`, `record-whatsapp` and
`record.wa` green next to plan 12's recorder suites; in the phone unit lane: `wa-labels`, `wa-screens`,
`wa-notifications`, `test/recorded/whatsapp/derive-wa-spec`, `generate-driver-data` (its WhatsApp cases next to
plan 12's Instagram ones), `whatsapp.flow`, `whatsapp-reconcile`, `whatsapp-fixtures` (14), `flows.whatsapp` and
`plan13-setup` green next to plans 05, 11 and 12; in the monitor lane plan 12's `phone-probe.bus-adapter`,
`phone-probe.scenario` (12), this plan's `phone-probe.whatsapp` (4) and `phone-probes` (2); in the console `canary.test.tsx`; the gate
prints eighteen `BRANCH` lines (nineteen when Task 20 recorded `D13-WA-LINK-MAX-CHARS`).

- [ ] **Step 2: The emulator lane still proves the runner** — the `emulator` job of `.github/workflows/v2-ci.yml` (D321)
on the pull request: green, `fallback-drill.emulator.spec.ts` included (plan 13 changed no runner step).

- [ ] **Step 3: The public-repository and Send-tap rules, by hand**

Run from the repository root:

```bash
git diff --name-only main...HEAD -- 'v2/services/phone/src/**' | grep -v '\.spec\.ts$' | xargs grep -l "SEND_BUTTON" | sort
git diff main...HEAD -- v2/services/phone/test/fixtures | grep -E "^\+" | grep -E "\+?9?0?5[0-9]{2}[ ]?[0-9]{3}[ ]?[0-9]{2}[ ]?[0-9]{2}" | grep -vcE "500[ ]?000[ ]?[0-9]{2}[ ]?[0-9]{2}"
git log --format=%B main..HEAD | grep -ciE "co-authored-by|generated with|anthropic|claude"
git diff --name-only main...HEAD | grep -c "^backend/\|^desktop/\|^frontend/"
```

Expected: the first (product files only: the derivation and its spec live under `test/`, and plan 01c's X10 detector
skips specs too) prints exactly `v2/services/phone/src/adapters/outbound/apps/send-tap.ts`,
`v2/services/phone/src/domain/apps/com.whatsapp.w4b/selectors.ts` and `v2/services/phone/src/domain/apps/com.whatsapp/selectors.ts`;
the second `0` (every mobile-shaped number added under the fixtures is in the reserved block `500 000 00 xx`); the
third `0` (no AI trailer or marker in any commit); the fourth `0` (v1 untouched, B8).

- [ ] **Step 4: Supervision is part of done** — with the release candidate deployed (Task 21), the owner checks on the
board and the Telefon screen: `phone.app:<WhatsApp Business>`, `phone.app-version`, `phone.channel`,
`phone.probe-marker`, `phone.unknown-dialog` green for the business account and `phone.app`, `phone.app-version` for the
probe account; `monitor.probe:WHATSAPP-transport` and `-full` `up`; `monitor.probe-evidence:WHATSAPP-transport` age below
60 minutes; the heartbeat of `phone` carries no new check name (plan 13 adds none: the WhatsApp state flows through
plan 11's checks). Spec B2 for WhatsApp (a logout found within 65 minutes) rests on that probe cadence: two failed
transport runs page P1; it is proven by the 24-hour probe check (runbook §7 check 9), never by logging the business
account out.

- [ ] **Step 5: Open the pull request**

```bash
git push -u origin feat/v2-13-whatsapp
gh pr create --base main --title "v2 phone: WhatsApp (plan 13)" \
  --body "Plan 13: WhatsApp on plan 12's recorder (rec-wa, the number rule of the sanitiser), the WhatsApp Business driver (wa.me, recipient proof, thread parser, ticks, weak to strong identity) generated from sanitised recordings, the WHATSAPP probe kind, the board's canary buttons, the canary and the real-app fallback drill."
```

Expected: the PR URL; CI green. The PR body carries no AI trailer or marker.

**Deliberately not in this plan:**

- Instagram (driver, message requests, the Instagram Lite probe) — plan 12; this plan uses plan 12's recorder,
  generator, device lane, decision reader, phone probe port and `PhoneProbeScenario` (D323, D327, D337); the board's
  canary buttons are this plan's, the Telefon screen's per-account button is plan 12's (D336).
- Provoking the login, restriction, logged-out and update screens on the real account: the restriction rules use
  WhatsApp's documented texts (UNVERIFIED) until one is seen; a logout is detected by the probe only, within 65 minutes
  (spec B2) — no ≤ 35-minute claim is made for WhatsApp; recording one of these screens later is a Task 13 re-run.
- WhatsApp channels, communities, status and broadcast lists beyond ignoring them; voice and video calls beyond logging
  a missed call; sending media (replies are text only, spec §7.5).
- Initiating a conversation (WhatsApp `canInitiate: false`, contracts §4.1).
- A single-tick literal recorded any other way than Task 13's B5a (the probe app force-stopped): when this phone's
  WhatsApp delivers anyway, B5a is listed as unrecorded and a reply to a customer whose phone is off settles
  `UNCONFIRMED{OUTCOME_UNKNOWN, TAP_UNVERIFIED}` (never re-sent) until a later recording shows the tick.
- The full recovery ladder, the power-loss drill and the 72-hour soak with WhatsApp live — plan 14.
- A second phone for the probe, or the probe in a work profile — not needed for WhatsApp (spec §7.5 "Prob hesapları":
  two apps on one phone).
