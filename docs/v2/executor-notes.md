# Executor notes — cross-plan checks

These are the cross-plan effects found after the last editing round of the sixteen Jeeta v2 plans (2026-10-03) that were not folded back into the plans; read the section of the plan you are about to execute before you start it (a plan without a section has no open note).
`docs/v2/contracts.md` wins over any plan text: where a note says "contracts.md says X", use X even where the plan's code, tests or Produces lines differ; a contradiction inside contracts.md is fixed in contracts.md first (roadmap rule 8).
A plan's "Contract additions" section, and every step that inserts or applies one of its blocks into `docs/v2/contracts.md`, is historical once merged: verify presence with `pnpm contracts:check` instead of re-inserting; only a contingency task edits a block marked **Conditional** (D335), and only when its recorded condition holds.
D-numbers are rows of the contracts decision table (D1–D356 when these notes were checked); task numbers are the plan's own, whichever part file holds the task.

## 01c — architecture fitness, test kit, CI

- When executing Task 12 (detectors for rule 14): create the detector as `v2/tools/arch/env-and-ports.arch.spec.ts` wherever
  the plan writes `config-and-ports.arch.spec.ts` (Task 12 and every later command or file list naming it); the assertions
  `assertEnvReadOnlyInConfig` / `assertPortsAreTypes` and the exemption keys `envReadOnlyInConfig` / `portsAreTypes` stay,
  because contracts.md (D345, §3.9 row 14) names the file `env-and-ports.arch.spec.ts`.

## 02 — auth service

- When executing Task 17 (first-operator seed): remove the `env = process.env` default of `runSeedCommand` in
  `v2/services/auth/src/composition/seed-operator.ts` and pass in an environment read by `composition/config.ts`, because
  rule 14 (D345) allows `process.env` only in `composition/config.ts` and D350 leaves this site to plan 02 with
  `EXEMPTION_TOTAL = 0`.

## 03 — monitor service

- When executing Task 5 Step 3 and `parentsOf` (`domain/incidents/dependency.ts`): do not add `'db-backed'` to
  `DependencyLink`, `DB_SAMPLED_CHECKS` or the edge `{ parent: 'db', child: '*', link: 'db-backed' }` (03-A9), drop the
  `'db-backed'` branch of `parentsOf`, and run the Postgres-down tests of Tasks 5 and 28 on the generated
  `DEPENDENCY_GRAPH` (`DEPENDENCY_EDGES` + `DB_SAMPLED_EDGES`: one `<reportedBy>.db` edge per catalog row marked
  `sampledFromDb`, 33 rows), because contracts.md (D341, D356) did not take 03-A9's shape (Task 30 Step 3's statement that
  03-A9 is in the document is wrong).
- When executing Task 5 (`domain/checks/derived.ts`, 03-A11): evaluate the pause from the `pauseWhile` field of the
  `monitor.device-lost` entry of `DERIVED_CHECKS` in `@jeeta/contracts` — `{ metric: 'recovery.activeRung', in:
  ['USB_POWER_CYCLE', 'REBOOT_DEVICE'], ageMetric: 'recovery.activeRungAgeMs', maxAgeMs: 180_000 }` — instead of a separate
  `DERIVED_PAUSES` / `DerivedPause` table with per-rung windows, because contracts.md (D340, §6.6(h)
  `DerivedCheckDef.pauseWhile`) owns the rule and the phone reports `recovery.activeRung` only while the rung's quiet
  window is open.
- When executing Tasks 2, 6, 7, 13, 19 and 20 (incident model, book, escalation, records, Postgres adapter, `state.json`):
  add `escalationStartedAt` (`DateTime? @db.Timestamptz(3)` on the incidents model and its baseline pair,
  `IncidentRecord.escalationStartedAt: Date | null`, `IncidentFileRowSchema.escalationStartedAt`), set it at the first P1
  notice, at a raise to P1 and when a maintenance window releases a held P1, and count the ntfy (+10 min) and e-mail
  (+30 min) steps of `ESCALATION` from it while `alertedAt` stays "first notification decided" (never moved by a raise),
  because contracts.md (D342, D347, §6.6(b), (e), (h)) anchors the ladder on `escalationStartedAt`, not on `alertedAt`
  as 03-A10 does.
- When executing Task 7 (maintenance windows): validate a window's entries with `maintenanceMaySilence(checkIdOrPattern,
  severity)` and `MAINTENANCE.p1Silenceable` (`['monitor.service-down:phone', 'phone.*']`) from `@jeeta/contracts`
  instead of the local `isPlannedPhoneWork`, because contracts.md (D339, §6.6(h)) defines that rule in code and the
  console's maintenance panel must offer exactly the same set.
- When executing Task 21 (alert channels): move `HttpAlertChannelFactory` from
  `v2/services/monitor/src/adapters/outbound/alert-channel.factory.ts` into `v2/services/monitor/src/composition/` and
  update its imports (Task 26 wiring and the tests), because rule 14 (D345, D350) lets `TelegramChannel`, `NtfyChannel`,
  `SmtpAlertEmail` and `HealthchecksDeadman` be constructed only in `composition/` or in their own files.
- When executing Task 30 (verification): run `pnpm arch:test env-parity 2>&1 | grep 'SKIPPED (no config.ts): monitor'` and
  expect no output, because D349 asks every service plan to show that rule 10 now checks its service (plan 02 Task 22 has
  the pattern).

## 04 — gateway and console

- When executing Task 13 (SSE endpoint): stop calling `new ExpressSseConnection(res)` in
  `v2/services/gateway/src/adapters/inbound/http/stream.controller.ts`; inject a connection factory built in
  `composition/`, because rule 14 (D345, D350) allows an adapter class to be constructed only in `composition/` or in the
  file that declares it.
- When executing Task 21 (`v2/console/src/board/MaintenancePanel.tsx`): offer the checks for which
  `maintenanceMaySilence(id, severity)` from `@jeeta/contracts` is true instead of
  `health.checks.filter((c) => c.severity !== 'P1')`, and change the test "maintenance offers only non-P1 checks and
  starts at the monitor time" to expect `monitor.service-down:phone` and the `phone.*` P1 checks too, because
  contracts.md (D339) admits those P1s for planned phone work and plans 12 and 13 need such a window around recordings
  and drills.
- When executing Task 24 (verification): run the D349 check for `gateway` (`grep 'SKIPPED (no config.ts): gateway'` on
  `pnpm arch:test env-parity` prints nothing), because every service plan proves rule 10 covers its service.

## 05 — phone liveness and device experiments

- When executing Task 2 (baseline migration): add `'KVKK_NOT_CONFIRMED'` after `'ACCOUNT_AI_OFF'` in
  `intents_outcomeCode_check`, because contracts.md (D348) adds it to `SEND_PERMIT_DENY_CODES` and `SEND_FAILURE_CODES`,
  and a phone send that the permit denies for KVKK settles its intent `FAILED` with that code.
- When executing Task 8 (process runner): stop spreading `process.env` in
  `v2/services/phone/src/adapters/outbound/adb/process-runner.ts` (`env: { ...process.env, ...opts.env }`) and pass the
  base environment from `composition/config.ts`, because rule 14 (D345, D350) allows `process.env` only there.
- When executing Task 29 (verification): run the D349 check for `phone` (no `SKIPPED (no config.ts): phone` line),
  because every service plan proves rule 10 covers its service.

## 06 — mail service

- When executing Task 1 (schema and baseline): add `'KVKK_NOT_CONFIRMED'` after `'ACCOUNT_AI_OFF'` in the baseline's
  `outbound_mail_code_check`, as contracts §6.2(b) and `MAIL_OUTCOME_CODES` have it, because a send that the
  conversation's permit denies for KVKK is recorded `REFUSED` with that code (D348) and the plan's DDL predates the gate.
- When executing Task 23 (verification): run the D349 check for `mail` (no `SKIPPED (no config.ts): mail` line), because
  every service plan proves rule 10 covers its service.

## 07 — conversation service

- When executing Tasks 1, 2, 5, 6, 10 and 17 (the KVKK declaration): contracts.md says `kvkkTransferConfirmedBy` is the
  confirming operator's id — Prisma `kvkkTransferConfirmedBy String?` (a `TEXT` column in the
  `20261003000000_settings_kvkk` pair), `SettingsViewSchema` `z.uuidv7().nullable()`, `SettingsRecord` `string | null`,
  written through `SettingsRepository.setNotice(tx, tenantId, aiNoticeText, privacyNoticeUrl, kvkk?: { confirmedAt: Date;
  confirmedBy: string } | null)` (§6.3(b), (c), (e), D338); plan 07 must use these instead of `Json? @db.JsonB`,
  `ActorSchema`, `Actor | null` and `setKvkkTransferConfirmed(tx, tenantId, { at; by: Actor } | null)` — Task 1's `Json\?`
  grep, Task 5's `{ kind: 'operator', … }` expectations and Task 17's `.kind !== 'operator'` check change with it —
  because plan 09 Tasks 9, 15 and 19 read the field as a UUIDv7 string.
- When executing Task 15 (`v2/tools/check-catalog.cjs`): insert only `'deploy/jeeta'` after `'deploy/nats'` and keep
  `'console'` (plan 04 Task 17) and `'experiments'` (plan 05 Task 22), giving
  `const dirs = ['.', 'console', 'deploy/nats', 'deploy/jeeta', ...['libs', 'services', 'tools', 'tests', 'experiments'].flatMap((d) =>`,
  because the plan's before/after lines predate those two plans, which land first.
- When executing Task 16 (architecture-fitness test): add no rule-6 exemption for S1 (`SELECT now() AS "dbNow"`) and
  correct D263 and the S1 comment of §6.3(b), which still call it "the single pinned exemption (count 1)", because plan
  01c's rule 6 does not flag a statement that names no table, a pinned exemption that silences nothing fails as stale,
  and contracts §3.9 fixes `EXEMPTION_TOTAL = 0`.
- When executing Task 19 (verification): run the D349 check for `conversation` (no `SKIPPED (no config.ts): conversation`
  line), because every service plan proves rule 10 covers its service.

## 08 — agent service

- When executing Task 21 (verification): run the D349 check for `agent` (no `SKIPPED (no config.ts): agent` line), because
  every service plan proves rule 10 covers its service.

## 09 — e-mail end to end

- When executing Task 9 (`v2/console/src/conversations/reason-text.ts`): add `KVKK_NOT_CONFIRMED` to `SUB.CANCELLED`, and
  turn the test `noReplyText({ reason: 'SEND_FAILED', code: 'KVKK_NOT_CONFIRMED', … })` and the E10 comment ("the AI turn
  ends FAILED, SEND_FAILED{KVKK_NOT_CONFIRMED}") into `CANCELLED{KVKK_NOT_CONFIRMED}`, because contracts.md (D348,
  `classifySettlement` in §6.3) settles a permit denial as noReply `CANCELLED{code}` with attention `SEND_FAILED{code}`.
- When executing Tasks 1, 4, 5, 8, 16 and 19 (the E1–E9 contract steps): insert nothing into `docs/v2/contracts.md`;
  verify with `pnpm contracts:check` and by finding the merged texts (E5: the `tools/email-e2e/**` row of §3.9 and D306;
  E7: the "Several BUSINESS mailboxes (plan 09, E7)" paragraph of §6.2(c) and D302; E9: the `probe-front` paragraph of §9.6
  and D346), because every E-addition is merged and a second copy would contradict the merged wording.

## 11 — phone messaging core

- When executing Task 1 Step 3: do not insert the "Contract additions" blocks; run `pnpm contracts:check` and confirm the
  C11 blocks are present, because they were merged in the second merge (D302–D322) and the step predates it.
- When executing Task 35 (`jeeta-phone account add`): drop `[--serial <serial>]` from `ACCOUNT_USAGE` and the parser (one
  phone per machine: "attach exactly one"), or add the flag to the §6.5(i) CLI table first, because contracts.md lists
  `account add --package <pkg> --identity <E.164|username> --display-name <name> [--user <n>] [--pair <accountId>]` with no
  `--serial`.
- When executing Task 37 (`v2/services/phone/src/domain/health/messaging-evaluators.ts`, `composition/messaging-checks.ts`):
  stop `evaluateApp` returning `down('MUTED')` (and its test `evaluateApp({ ...app, muted: true })` → `down`), and report
  the check `phone.app-muted:<acct>` (K2, 60 s, P2; metrics `muted` and `mutedChats` = muted non-group threads, null where
  the driver records no mute icon), down while a BUSINESS account's `muted` holds, because contracts.md (D344, §6.5(f))
  grades `muted` there and keeps `phone.app` (P1) for not installed, logged out or halted.
- When executing Tasks 19 and 39 (`SimAdb`, `SimAppium`, `SimulatedPhoneAdb`): build them on plan 05's `FakeAdb`
  (`v2/services/phone/test/fakes/fake-adb.fake.ts`) or the test kit's scripted doubles, or state in the task why they
  must be separate, because contracts.md (D354, §3.8) asks plan 11 for one of the two.

## 12 — Instagram DM

- When executing Task 12 (the recording procedure) and Task 24 (runbook section "4. The fallback drill on the real app"):
  before `sudo systemctl stop jeeta-phone`, open a planned-phone-work maintenance window on the board
  (`POST /api/monitor/maintenance` listing `monitor.service-down:phone` and the `phone.*` checks, at most 2 h, step-up over
  1 h), because contracts.md (D339) made that the one P1 exception for recordings and drills, and without it the stop
  pages a P1.

## 13 — WhatsApp

- When executing Task 10 (muted chats, `AppWatch.recordMuted` in `v2/services/phone/src/application/apps/app-watch.ts`):
  feed the number of muted non-group BUSINESS threads into the `mutedChats` metric of `phone.app-muted:<acct>` (the check
  plan 11 Task 37 adds under D344) and expect that check, not `phone.app`, to go down, because contracts.md (D330, D344)
  moved the muted alarm to the P2 check.
- When executing Tasks 5 and 13 (recording) and Task 20 (the real-app drill): open a planned-phone-work maintenance
  window (`monitor.service-down:phone` and `phone.*`, at most 2 h) before `sudo systemctl stop jeeta-phone` instead of
  acknowledging the P1 page as the plan header says, because contracts.md (D339) provides that exception for exactly
  these sessions.

## 14 — hardening

- When executing Tasks 10, 11 and 12 (`rewrap-secrets` CLIs): remove the `env = process.env` default of
  `rewrapSecretsCli(argv, env, print)` in `v2/services/{auth,mail,monitor}/src/composition/cli.ts` and pass the environment
  read in each service's `composition/config.ts`, because rule 14 (D345, D350) allows `process.env` only there.
- When executing Task 16 and the soak of Task 25: if a soak fails only on `S2-services` minutes in which the phone service
  was not green during a real ladder reboot, take it to the owner rather than relaxing S2, because S2 (every service green
  in at least 99.9 % of the minutes) still counts reboot minutes while only the "no P1" criterion excludes the
  device-lost grace.

## Known limits accepted in the plans

- A probe through a real mail provider (its own DKIM/DMARC `Authentication-Results` stamp) and STARTTLS against a real
  server are proven only by the owner on the machine (plan 06 Task 23, plan 09 Task 20); CI passes on the `probe-front`
  stamp and implicit TLS (D346).
- Microsoft 365 mailboxes cannot log in to IMAP with a password and XOAUTH2 is not planned (spec §16): Kurulum only warns
  (plan 09 Task 14) and the mailbox-binding runbook says so (plan 14 Task 20).
- The KVKK legal work (standard contract with the model provider, Board notification, privacy notice) is the owner's; until
  the declaration and the privacy link are recorded, every customer turn waits for a human under
  `AUTOMATION_SUPPRESSED{KVKK_NOT_CONFIRMED}` and only probes get AI replies (plans 07, 09, 10; D338, D348).
- Real model answers are judged only on demand: the reply-quality suite is scripted in CI and live on request (plan 08
  Task 18), and the compose smoke uses a scripted model (plan 09).
- The alert channels (Telegram, ntfy, the independent e-mail, healthchecks.io) and the M1 alarms built on them are proven
  only with the owner's accounts on the machine (plan 03 Task 30 Step 2).
- Every on-device fact comes from plan 05's experiments on the owner's phone, and experiments 2–6 wait for the Meta risk
  acceptance; the contingency tasks of plans 05, 08 and 11–14 and the **Conditional** contract blocks (D335) apply only
  when `docs/v2/device-experiments.md` records their condition.
- The login, logged-out and restriction screens of Instagram and WhatsApp are never provoked: the restriction wording is
  seeded and UNVERIFIED (D331), an Instagram logout is found within 35 min by the active login check and a WhatsApp
  logout only by the probe, within 65 min (D343; plans 03, 12, 13).
- Instagram records no per-chat mute icon: `mutedChats` is null for Instagram and the set-up runbook rule "hiçbir sohbeti
  sessize alma" replaces the check (D330, D344; plans 11, 12).
- The USB power-cycle and reboot rungs are proven only on the real hub and phone (plan 14 Tasks 7 and 25; the emulator
  covers the device-side rungs in Task 8); until plan 14 lands, `device-recover` answers `PHONE_RECOVERY_UNAVAILABLE`
  `{reason: 'LADDER_NOT_BUILT'}` and the monitor's device-lost pause has no metric to read (plans 03, 11).
- The power-loss drill, the clean-machine drill and the 72-hour soak need the owner's machine for days and never run in
  CI (plan 14 Task 25).
- That the `+90 500 000 00 00`–`99` range used in committed test data belongs to no Turkish operator is UNVERIFIED (D249;
  plans 01a, 01c, 12, 13).
## Adaptations recorded after the last contracts merge (not folded into the plans)

`docs/v2/contracts.md` (decisions D348–D356) settled the last name and type differences. Where a plan still carries the
older form, the executor follows the contracts document:

- **01c:** the rule-14 detector file is `env-and-ports.arch.spec.ts` (not `config-and-ports.arch.spec.ts`); port files may
  hold no `as const` data and no value imports (re-exports `./…` are allowed); adapters are constructed only in `composition/`.
- **02:** `seed-operator.ts` must not read `process.env` directly — the read moves into `composition/config.ts` (rule 14).
- **03:** the database-sampled dependency edges come from the catalog's `sampledFromDb` and `DB_SAMPLED_EDGES` (drop
  `db-backed`, `DB_SAMPLED_CHECKS` and any wildcard edge; Task 5 Step 3 becomes a check that the generated edges exist); the
  P1 escalation ladder counts from `incidents.escalationStartedAt` (not `alertedAt`); maintenance may silence a P1 only under
  D339's condition (`monitor.service-down:phone`, `phone.*`); the device-lost pause is read from `DERIVED_CHECKS[].pauseWhile`
  (metric `recovery.activeRung`, age `recovery.activeRungAgeMs`, cap 180 s) rather than a local `DERIVED_PAUSES` table;
  `alert-channel.factory.ts` lives in `composition/`.
- **04:** `stream.controller.ts` gets its dependencies from a factory built in `composition/`; the account-AI toggle route
  never answers `CONV_KVKK_NOT_CONFIRMED` (the KVKK gate acts at ingest, policy and permit, not on `set-account-ai`).
- **05:** `process-runner.ts` reads its environment through `composition/config.ts` (rule 14).
- **07:** `settings.kvkkTransferConfirmedBy` is the operator id (`String?` in Prisma, `z.uuidv7().nullable()` on the wire),
  not an `Actor` JSON; the two KVKK columns live in the conversation baseline migration (there is no separate
  `20261003000000_settings_kvkk` pair); the repository method is `setNotice(…, kvkk?)`, not `setKvkkTransferConfirmed`.
- **08:** Task 20 (the `D-NEWLINE-SENDS-IG = yes` contingency) does not add a `D167b` decision row — the rule is folded into
  D167 as a Conditional.
- **09:** Task 16's E9 insertion into `contracts.md` becomes a presence check; after a send-fence denial the triggering turn's
  reason is `CANCELLED{KVKK_NOT_CONFIRMED}` — `SEND_FAILED{KVKK_NOT_CONFIRMED}` is the attention kind/code, not the reason.
- **11:** reuse plan 05's `FakeAdb` (recorded in contracts §3.8, D354) for application tests, or record in the plan why its own
  simulators stay separate.
- **14:** the three `cli.ts` environment defaults move to `composition/config.ts` (rule 14); Task 1 Step 5 takes its
  "already carried" branch because contracts C14-4 already holds the `activeRung` wording.
