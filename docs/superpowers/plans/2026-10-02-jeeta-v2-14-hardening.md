# Jeeta v2 Hardening (14) Implementation Plan (part 1 of 3)

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Make v2 survive a month alone: the phone's full recovery ladder (adb server restart, USB re-authorisation, USB port power cycle through the switchable hub, device reboot at most 3 a day) running by itself, a key rotation that re-seals every sealed value without ever losing one, a power-loss drill and a clean-machine drill with exact pass criteria and recorded evidence, an alert review that tunes alarms from real incidents without ever relaxing a P1, a 72-hour soak test (with the 8-day adb tail) that passes only on evidence, and the complete runbook set of spec §12.8.

**Architecture:** Three homes, each hexagonal. (1) The phone service (`v2/services/phone`): a pure ladder (`src/domain/recovery/ladder.ts`) decides the next rung from the device state, the UI and Appium health; the application's `RecoveryLadder` runs it on the 1 s ticker `phone.recovery-ladder` through the existing `device-recover` command and `phone.recover` job, which gain the four L3 rungs behind the new `UsbControl` port (adapter: `uhubctl` and the sysfs `authorized` file); its state rides on the `phone.device` heartbeat check. (2) `@jeeta/persistence-pg` gains one shared re-seal routine (`rewrapSealedColumns`, `runRewrapSecrets`) that auth, mail and monitor expose as `node dist/composition/cli.js rewrap-secrets [--check|--verify]`. (3) The host tool `@jeeta/ops` (plan 10) gains `secrets rotate`, `alert-review`, `soak`, `power-drill` and `verify-restore`, each a use case over plan 10's ports (three ports get one method each), plus two systemd units. The drills that need the real machine, phone, hub or power are exact owner procedures in the runbooks, with their pass criteria computed by `jeeta-ops` and their evidence recorded under `docs/v2/drills/`.

**Tech Stack:** TypeScript 6.0.3 (`strict`, `noUncheckedIndexedAccess`, `module: node20`, CommonJS), Node 24.21.0, pnpm 12.8.1 (catalog only), zod 4.6.5, Prisma 7.10.0 + `@prisma/adapter-pg` 7.10.0, pg 8.23.1, PostgreSQL 16.15, NATS 2.15, Jest 30.5.2 + @swc/jest 0.2.39; on the host: Ubuntu Server 24.04 LTS packages `uhubctl` (≥ 2.5.0, checked by the install script) and systemd; the Android emulator lane of plan 11 (`emulator` job, platform android-34). **No new npm package and no new catalog pin.**

**Spec:** `docs/superpowers/specs/2026-10-02-jeeta-v2-architecture-design.md` (sections §9.5 L0–L4 recovery ladder; §12.7 power loss; §12.8 runbooks; §10.2 secrets, key rotation, quarterly clean-machine drill; §12.2 power-switching hub, charge limit; §12.6 restore order; §15.2 "adb yetkisi yeniden başlatmadan ve 8 günden sonra da durur"; §3 B6 dead-man alarm, B7 72-hour soak; §14 M5) and
`docs/v2/contracts.md` (§0 D40, D186, D201, D233, D234, D282, D317; §1.7 error codes; §3.4 `@jeeta/persistence-pg`; §3.6 `@jeeta/crypto` `SecretBox`; §6.1(b) auth "Sealing"; §6.2(b) `mailbox_secrets`, `probe_marker_keys`; §6.5(a) phone env, §6.5(c) `device-recover`, §6.5(e) "Self-healing" and `UsbControl`, §6.5(f) `phone.device`, §6.5(i) host rules; §6.6(b) `alert_channels`, `probe_secrets`, local files, §6.6(g) `GET /snapshot`; §8 audit vocabularies; §9.3 host layout, §9.4 host jobs, §9.6 "Key rotation")

**Depends on:** every earlier plan, merged to `main` before this branch is cut: `2026-10-02-jeeta-v2-01a-foundation-workspace-libs.md`, `2026-10-02-jeeta-v2-01b-foundation-bus-persistence-infra.md` (with `-part-2.md`, `-part-3.md`: `tests/libs-contract`, `pg-subject.ts` `migratedSchema`), `2026-10-02-jeeta-v2-01c-foundation-arch-testkit-ci.md`, `2026-10-02-jeeta-v2-02-auth-service.md` (the sealed columns, `seed-operator.ts` as the CLI pattern), `2026-10-02-jeeta-v2-03-monitor-service.md` (with parts 2, 3: `state.json`, `RestoreStateUseCase`, `GET /snapshot`), `2026-10-02-jeeta-v2-04-gateway-console.md`, `2026-10-02-jeeta-v2-05-phone-liveness-device-experiments.md` (with part 2: `PHONE_USB_*` env, `install-phone-host.sh`, experiment `cap`, `docs/v2/device-experiments.md`), `2026-10-02-jeeta-v2-06-mail-service.md` (with parts 2, 3), `2026-10-02-jeeta-v2-07-conversation-service.md` (`restore-hold`, `global-stop.md`), `2026-10-02-jeeta-v2-08-agent-service.md`, `2026-10-02-jeeta-v2-09-email-end-to-end.md`, `2026-10-02-jeeta-v2-10-operations-baseline.md` (with part 2: `@jeeta/ops`, its ports, `FakeMachine`, `host-files.txt`, the runbooks), `2026-10-02-jeeta-v2-11-phone-messaging-core.md` (with parts 2–4: `DeviceRecover` in `application/use-cases/device-recover.use-case.ts`, `RecoverDeviceJob` in `application/use-cases/recover-device-job.use-case.ts`, `composition/messaging.ts`, `adapters/inbound/schedule/tickers.ts`, `checks.ts`, `wiring.ts`, the emulator lane, `phone-labels.ts`), `2026-10-02-jeeta-v2-12-instagram-dm.md` (with parts 2, 3: Task 1's shared decision reader `v2/tools/experiments-gate/decisions.mjs`, which Task 1 of this plan imports; and, only if its contingency Task 26 ran, the role-aware `AppFlowRegistry.get(accountPackage, role?)`, which Task 4's replacement of `recover-device-job.use-case.ts` keeps) and `2026-10-02-jeeta-v2-13-whatsapp.md` (their probe scenarios run in the soak; no selector, flow or screen of plans 12 and 13 is used here).

This plan is split in three files (PLAN-RULES 18), executed in order on the same branch: **part 1** (this file) holds the global sections, the Contract additions, the file map and Tasks 1–8 (the phone's recovery ladder); **part 2** (`2026-10-02-jeeta-v2-14-hardening-part-2.md`) Tasks 9–16 (re-sealing, key rotation, the ops ports, the alert review, the soak); **part 3** (`2026-10-02-jeeta-v2-14-hardening-part-3.md`) Tasks 17–26 (the power-loss drill, the clean-machine drill, the host wiring, the runbook set, the four experiment-gated contingencies, the owner's operations and the verification).

## Global Constraints

- Branch `feat/v2-14-hardening`, cut from `main` after plans 01a–13 are merged; never commit on `main`. Plain conventional commits `feat(v2-<scope>): …` / `test(v2-<scope>): …` / `docs(v2-<scope>): …` with scope `v2-phone`, `v2-libs`, `v2-auth`, `v2-mail`, `v2-monitor`, `v2-ops`, `v2-console` or `v2-docs`, and **no** AI/Claude trailer, footer, co-author line or marker anywhere (commit, branch, PR title or body). Author and committer are the owner.
- v1 is read-only (spec §5.2, B8): nothing outside `v2/` and `docs/v2/` changes.
- Every command runs from `v2/` unless the step names another directory; commits run from the repository root (`cd ..` first, `cd v2` after). Behind a TLS-inspecting proxy only: `export NODE_EXTRA_CA_CERTS=/etc/ssl/certs/ca-certificates.crt` (contracts §11 e.1).
- Versions only through the catalog (`catalog:` / `workspace:*`), never `latest`, never a caret (D48). This plan adds **no** npm package. The host package `uhubctl` comes from Ubuntu 24.04's archive; `install-phone-host.sh` refuses a version below 2.5.0 (Linux ≥ 6.0 switches a port through its `disable` file, which uhubctl supports from 2.5.0).
- Hexagonal (spec §6.1, PLAN-RULES 3): `domain/**` pure (no `node:*`, no `process`, no clock, no timers); `application/**` only ports; adapters at the edge (`node:child_process` only in the phone's `adapters/outbound/host/**` and `adapters/outbound/adb/**`, and in `deploy/ops/src/adapters/process.ts`); wiring only in `composition/`.
- The ladder never makes things worse (spec §9.5): `unauthorized`, thermal status ≥ `moderate` and battery ≤ 20 % run **no** rung (a human); the same rung at most 3 times an hour; `REBOOT_DEVICE` at most 3 times in 24 hours and never while `PHONE_RECOVERY_REBOOT=disabled`; a configured-but-absent USB rung is skipped, never attempted; after a `REBOOT_DEVICE` the device-lost ladder stays quiet for 180 s; a ladder that ran out of rungs waits for a human or for the device to be healthy, never loops.
- Key rotation never loses a sealed value (spec §10.2, D40): a ring only grows (a new current key in front, every old key kept — HMAC rows need them for ever); the off-site secret package holds the new key **before** anything is sealed with it; a value that does not open is left as it is and fails the run; HMAC tables are never rewritten.
- Drills and the soak **measure**, they never help: no `jeeta-ops` command of this plan restarts, pauses or changes anything during a drill or a soak (only `secrets rotate` changes the machine, and only when the operator runs it).
- Missing infrastructure → a test **fails, never skips** (spec §13.1). Docker-backed suites label every container (`jeeta-v2-test=1` through `@jeeta/test-kit`) and remove it.
- The repository is public (spec §10.6): no secret, real phone number, address, customer text, screenshot or UI dump in any committed file; test data synthetic (`example.com`/`example.org`, `+90 500 000 00 0X`, `TESTSERIAL01`); evidence files under `docs/v2/drills/` hold ids, codes, counts and times only.
- The soak and the drills cover the phone channels generically: through plan 11's `phone.device` check, plan 03's probe slots (`WHATSAPP-*`, `INSTAGRAM-*`, `EMAIL-*`) and the monitor's snapshot — never through a plan 12 or plan 13 selector, flow or screen.

## Review Focus

1. **The ladder makes the phone worse** — a reboot past 3 in a day or while disabled, a rung on an unauthorized, hot or low-battery phone, a loop after the last rung, a reboot that restarts the device-lost ladder, a USB rung attempted without a hub: `v2/services/phone/src/domain/recovery/ladder.spec.ts` "a device lost during the reboot quiet window opens no new episode", "unauthorized, a hot phone and a nearly empty battery go to a human: no rung, ever", "an unavailable rung is skipped at once, not waited for", "… then stays exhausted" (Task 3); `src/application/use-cases/device-recover-l3.spec.ts` "a fourth reboot within 24 hours is refused by the command and skipped by the job", "a reboot whose adb call fails still counts", "refuses the rungs this machine has not configured, and the reboot when it is switched off" (Task 4); `src/application/device/recovery-ladder.spec.ts` "a hot phone or an unauthorized one: no rung is asked for" (Task 5).
2. **The USB control touches the wrong device or a shell** — a hub location or sysfs path that is not a plain USB name, an argument through a shell, a failure that looks like success, a root hub opened to `jeeta-phone`: `src/adapters/outbound/host/usb-control.adapter.spec.ts` "cycles exactly the configured hub port with an argv array", "is unavailable — and never spawns — without a hub, with a half configuration or a malformed location", "a uhubctl that fails, times out or cannot start is a retriable COMMON_INTERNAL" (Task 2); `src/adapters/inbound/cli/usb-locate.command.spec.ts` "a phone on a root port gets only the sysfs line and no udev rule" (Task 7).
3. **A key rotation loses a secret** — a value that does not open afterwards, a ring written with another owner or mode, the new key not in the off-site package before anything is sealed with it, a rewrap that overwrites a row the service changed meanwhile, a rewrap before the new instance is green: `v2/libs/persistence-pg/src/rewrap.spec.ts` "a value that does not open is left as it is and fails the run" and `v2/tests/libs-contract/test/rewrap-sealed-columns.contract.spec.ts` "a value the service changed between the read and the write is skipped, never overwritten" (Task 9); the three `rewrap-secrets.component.spec.ts` (Tasks 10–12); `v2/deploy/ops/src/application/rotate-key.use-case.spec.ts` "new key in front of the old ones, package refreshed first", "a failed package refresh puts the old ring back and restarts nothing", "a service that does not come back green stops the rotation before any rewrap" (Task 14).
4. **A drill or the soak passes on missing evidence** — an unsampled minute counted green, a soak shorter than 72 h called PASS, a probe that ran before the power loss counted, a monitor that did not answer read as healthy, an operator intervention not seen: `v2/deploy/ops/src/domain/soak.spec.ts` "before 72 hours: INCOMPLETE, never PASS; a minute without a sample is not green, so gaps FAIL", "what the minute samples cannot see: a P1 between two samples, two system-side failures inside one minute, an unreadable history", "an operator intervention or a release update during the soak: FAIL" (Task 16); `src/application/power-drill.use-case.spec.ts` "a probe that ran before the power loss proves nothing; a slow phone, a slow stack or a stack red at the end fails" (Task 17); `src/application/verify-restore.use-case.spec.ts` "a sealed value that does not open fails the drill, and so does a probe that never passes" (Task 18).
5. **The alert review relaxes a P1 or reads customer data** — a flapping or noisy P1 proposed for tuning, a query that reads `conversationId`, `ackNote` or a transition's free text, a forged window injected into the SQL: `v2/deploy/ops/src/domain/alert-review.spec.ts` "flapping: a P2 check may be tuned, a P1 check — by its incidents or by the check catalog — is never relaxed", "the query reads codes and ids of one tenant and window only, never customer fields, and refuses a forged window" (Task 15).

## Contract additions

Each entry is in the form it takes in `docs/v2/contracts.md`. C14-1 … C14-10 are already merged into that document
(C14-11 is there too, marked **Conditional** per D335, next to D282 and after the §6.5(f) table); Task 1 Step 5 checks
that each one is present and adds the only part not yet merged — the two `recovery.activeRung` metrics of C14-4
(amended 2026-10-03 for the device-lost grace of spec §10.5). Task 21 removes C14-11's marker and applies it. Where the
spec and `contracts.md` disagreed, the spec won and the entry says so. The public API of
`@jeeta/persistence-pg` grows (C14-7); no other library's API changes, and the libraries stay exactly ten packages.

**C14-1 — §6.5(e) port `usb-control.port.ts` (replaces the block of that name):**

```ts
// usb-control.port.ts (uhubctl for the hub's port power; the sysfs `authorized` file for re-authorisation, §6.5(i))
export interface UsbControl {
  powerCycleAvailable(): boolean;                                   // PHONE_USB_HUB_LOCATION and _PORT set and well-formed
  reauthorizeAvailable(): boolean;                                  // PHONE_USB_SYSFS_DEVICE set and well-formed
  powerCycle(): Promise<Result<void, AppError>>;                    // uhubctl -l <loc> -p <port> -a cycle -d 3
  reauthorize(): Promise<Result<void, AppError>>;                   // <sysfs>/authorized ← "0", 2 s, ← "1" (3 tries)
}
```

Not configured → `PHONE_RECOVERY_UNAVAILABLE` (`details.reason` `NO_USB_HUB` / `NO_SYSFS_PATH`); a malformed location
(not `^[0-9]+(-[0-9]+(\.[0-9]+)*)?$`), port (not 1–32) or path (not `/sys/bus/usb/devices/<bus>-<port>[.<port>…]`) counts
as not configured; a failed run → `COMMON_INTERNAL`, retriable, `details` `{ step, exitCode, timedOut, spawnFailed }` or
`{ step, phase, cause }`. Arguments are an argument array, never a shell.

**C14-2 — §6.5(a) `PhoneEnvSchema`:** add `PHONE_RECOVERY_REBOOT: z.enum(['enabled', 'disabled']).default('enabled')`
(`disabled` when device experiment `D-ADB-AUTH-AFTER-REBOOT` recorded `lost` or `no-boot`: a reboot would leave the
phone `unauthorized`). The comment of `PHONE_USB_SYSFS_DEVICE` becomes "set by the operator from
`jeeta-phone usb locate --env` (C14-5)": `doctor --fix` runs as `jeeta-phone` and cannot write the root-owned
`phone.env` (spec §10.5), so the earlier "set by `doctor --fix`" cannot happen.

**C14-3 — §6.5(e) "Self-healing", the automatic ladder (replaces C11-8 / D317's staging paragraph):** every rung of the
table runs. The ladder (`phone.recovery-ladder`, 1 s) keeps one episode per trigger: it starts when the trigger has held
for its time, runs the rungs in order through `device-recover` (actor `{ kind: 'system', id: 'phone:recovery-ladder' }`,
`requestedBy: 'ladder'`), waits the table's time after a rung that started, and moves on at once past a rung that is not
configured on this machine or is rate-limited. After `RESTART_ADB_SERVER`, `USB_REAUTHORIZE`, `USB_POWER_CYCLE` the
device-lost trigger stays quiet 30 s, 30 s, 60 s; after `REBOOT_DEVICE` 180 s (the reboot itself takes the device
away). After the last rung the episode is `exhausted` and runs nothing more until the device is `ready` with UI and
Appium up (the episode ends) or the trigger changes. `unauthorized`, thermal ≥ `moderate`, battery ≤ 20 % → `human`, no
rung. The ANR row is served by plan 11's dialog policy inside the flow (its second action closes and restarts the app);
when that policy is exhausted the flow goes human (spec §9.5 "çözemediğini insana bırakır"), so the ladder never runs
`RESTART_APP` by itself. `REBOOT_DEVICE` is limited to 3 in 24 h (`PHONE_RECOVERY_RATE_LIMITED`,
`details.reason: 'REBOOTS_PER_DAY'`; the hourly limit carries `'SAME_RUNG_PER_HOUR'`) and refused with
`PHONE_RECOVERY_UNAVAILABLE` `details.reason: 'REBOOT_DISABLED'` while `PHONE_RECOVERY_REBOOT=disabled`. The `phone.recover`
job re-checks both limits and finishes without a run when one is reached. Every attempt is journaled under code = the
rung itself, `OK` or `FAILED` (spec §9.5 "aynı adım saatte en çok 3 kez" counts attempts: a reboot whose `adb reboot`
call timed out because the phone went away still took the phone away, and must count toward the 3 a day); the failure's
error code goes to the `RECOVERY_RUN` audit detail `error` (plan 11's `<rung>:<error code>` journal code is retired with
it). `LADDER_NOT_BUILT` is retired. `requestedBy` of `PhoneDeviceRecover` jobs and of the
`RECOVERY_RUN` audit detail is `'gateway' | 'monitor' | 'ladder'`.

**C14-4 — §6.5(f) `phone.device:<dev>` metrics:** add `recovery.state` (`idle` | `waiting` | `running` | `human` |
`exhausted`), `recovery.trigger` (`DEVICE_LOST` | `DEVICE_NOT_READY` | `APPIUM_DOWN` | null), `recovery.step` (index of
the next rung), `recovery.human` (`UNAUTHORIZED` | `THERMAL` | `BATTERY_LOW` | null), `recovery.lastRung`,
`recovery.lastRungAgeMs`, `recovery.lastRecovered` (the trigger of the last episode that ended healthy),
`recovery.powerCycleAvailable`, `recovery.reauthorizeAvailable`, `recovery.rebootEnabled`, `recovery.activeRung` (the
rung the ladder started whose quiet window is still open while its episode lasts — `RESTART_ADB_SERVER`,
`USB_REAUTHORIZE`, `USB_POWER_CYCLE` (60 s) or `REBOOT_DEVICE` (180 s) — else null) and `recovery.activeRungAgeMs` (how
long ago that rung started, on the phone's monotonic clock like `recovery.lastRungAgeMs`; null with no active rung).
The monitor's `monitor.device-lost` pauses its 30 s count, for at most 180 s, while `recovery.activeRung` is
`USB_POWER_CYCLE` or `REBOOT_DEVICE` — any other rung, null or an absent metric pauses nothing (spec §10.5 "Kurtarma merdiveninin kendi başlattığı USB güç döngüsü ve cihaz
yeniden başlatması sırasında bu sayaç en çok 180 saniye duraklar; kurtarma başarısızsa P1 yine gider"; plan 03).
Informational: the state and severity of `phone.device` do not change.

**C14-5 — §6.5(i) host rules and CLI:** `jeeta-phone usb locate [--env|--udev]` (runs as `jeeta-phone`, writes
nothing) prints the phone's `PHONE_USB_SYSFS_DEVICE`, `PHONE_USB_HUB_LOCATION` and `PHONE_USB_HUB_PORT` lines (the USB
device whose `serial` is the adb serial; its hub and port from the sysfs name) and the udev rule
`/etc/udev/rules.d/52-jeeta-usb-hub.rules` for that hub's vendor: the hub's device node `GROUP="jeeta-phone",
MODE="0660"` and its ports' `disable` files group-writable by `jeeta-phone`. The operator copies both as root (runbook
`phone-recovery.md` §2); `uninstall-phone-host.sh` removes the rule file. A phone on a root port gets no rule (no root
hub is ever opened to `jeeta-phone`) and no power-cycle rung. `install-phone-host.sh` installs Ubuntu's `uhubctl` and
refuses a version below 2.5.0.

**C14-6 — D186 amended:** with the risk gate closed the ticker `phone.recovery-ladder` keeps running (device
supervision, spec §7.5 "yalnız cihazın canlılığını izler"; no ladder rung opens or touches a Meta app — `RESTART_APP`
is not a ladder rung, C14-3).

**C14-7 — §3.4 `@jeeta/persistence-pg` public API (addition):**

```ts
export interface SealedAad { tenantId: string; service: 'auth' | 'mail' | 'monitor'; table: string; column: string; rowId: string }
/** The part of @jeeta/crypto's SecretBox the re-seal needs (structural: persistence-pg does not depend on crypto). */
export interface SealedValueBox {
  readonly currentKeyId: string;
  needsRewrap(sealed: string): boolean;
  rewrap(sealed: string, aad: SealedAad): string;
  open(sealed: string, aad: SealedAad): string;
}
/** shape 'json-sealed': a jsonb column holding { "sealed": "s1.…" } (auth's stored replies, D266). rowIdSql is a fixed
 *  expression of the owning service's table section, never input; table/column/keyIdColumn are checked identifiers. */
export interface SealedColumn { table: string; column: string; rowIdSql: string; shape: 'text' | 'json-sealed'; keyIdColumn?: string }
export interface ColumnReport { table: string; column: string; total: number; stale: number; rewrapped: number; skipped: number; unopenable: number; opened: number }
export type RewrapMode = 'rewrap' | 'check' | 'verify';
export declare const REWRAP_PAGE: 200;
export declare const REWRAP_USAGE: 'usage: node dist/composition/cli.js rewrap-secrets [--check|--verify]';
/** Pages by row id; one statement per row, a compare-and-set on the old value (a row changed meanwhile is `skipped`). */
export declare function rewrapSealedColumns(db: SqlClient, o: { tenantId: string; service: 'auth' | 'mail' | 'monitor'; columns: readonly SealedColumn[]; box: SealedValueBox; mode: RewrapMode; pageSize?: number }): Promise<ColumnReport[]>;
export declare function formatRewrapReport(reports: readonly ColumnReport[], mode: RewrapMode): { lines: string[]; exitCode: 0 | 1 | 3 };
export declare function rewrapAuditDetail(reports: readonly ColumnReport[], kid: string): Record<string, string | number>;
/** The whole `rewrap-secrets` command: argument, walk, `extra` reports, print, and in rewrap mode one SECRETS_REWRAPPED
 *  audit row (actor `<service>:cli`, targetKind 'secret-key-ring', targetId the new kid). 2 = bad usage. */
export declare function runRewrapSecrets(args: readonly string[], d: { db: SqlClient; uow: UnitOfWork; audit: AuditLog; ids: IdGenerator; clock: Clock; tenantId: string; service: 'auth' | 'mail' | 'monitor'; columns: readonly SealedColumn[]; box: SealedValueBox; extra?: (mode: RewrapMode) => Promise<ColumnReport[]>; print: (line: string) => void }): Promise<number>;
```

**C14-8 — §9.6 "Key rotation" (replaces the paragraph's procedure; its rules stay):** the operator runs
`sudo jeeta-ops secrets rotate <auth|mail|monitor|conversation|phone>`, which, in this order: refuses unless the service
is green; writes the ring file with a new current key `k<YYYYMMDD>-<6 hex>` in front of every old key (same owner, mode
0400); runs `backup logical` then `backup offsite` so the off-site secret package holds the new key before anything
is sealed with it (a failure writes the old ring back and stops); recreates the service's container (`up -d --no-deps
--force-recreate --wait`: a bind-mounted secret file replaced by rename is seen only by a new container — proven
2026-10-03) or restarts `jeeta-phone.service`, and waits ≤ 180 s for it to be green as a new instance; for auth, mail and
monitor runs `node dist/composition/cli.js rewrap-secrets` in a one-shot container of the service (`docker compose run
--rm --no-deps -T <svc> …`), recreates the monitor once more (it rewrites its `state.json` copies from the database at
start, §6.6(b)), then polls `rewrap-secrets --check` every 2 s for ≤ 60 s until it exits 0. `rewrap-secrets` exit
codes: rewrap 0 / 1 (a value did not open — left as it is); `--check` 0 nothing stale / 3 something stale / 1 unopenable;
`--verify` (opens every value, changes nothing) 0 / 1; 2 bad usage. Lines: `<table>.<column> <rewrapped>/<total>`,
`… <stale>/<total> stale`, `… <opened>/<total> opened`, each with ` skipped <n>` / ` unopenable <n>` when not zero; the
monitor adds `state.json.alertChannels …` in `--check` and `--verify` (it never writes `state.json`). `conversation` and
`phone` only restart (no sealed column). Old keys are never removed by the tool. A run interrupted after the ring was
written (terminal closed, power lost) is finished by running `backup logical` and `backup offsite` first and then the
rotation again (runbook `secret-key-rotation.md` §4): the ring grows by one more key, nothing is lost.

**C14-9 — §9.3 / §9.4 host layout of plan 14:** `jeeta-ops` commands `secrets rotate <svc>`, `verify-restore
[--wait-probe EMAIL|WHATSAPP|INSTAGRAM]`, `alert-review --since <ISO> [--until <ISO>]`, `soak start [--hours 72]
[--tail-hours 120] | sample | status | report` (report exit 0 PASS, 1 FAIL, 3 INCOMPLETE; besides the minute samples the
report reads, as the cluster superuser and codes and ids only, `v2_monitor.incidents` (P1 opened in the window),
`v2_monitor.probe_runs` (`SCHEDULE`/`RETRY` runs started in the window that ended `PASSED` or `FAILED`), the
`audit_log` of `v2_mail`, `v2_conversation`, `v2_phone`, `v2_monitor` (operator interventions; the `breakglass`
`SENDS_HALTED`) and `v2_phone.audit_log` `RECOVERY_RUN` rows with `detail.rung = 'REBOOT_DEVICE'`; an unreadable monitor
history fails `S3`/`S4`), `power-drill arm | record | report [--power-on-at <ISO>]` (PASS also needs every service green
at the end of the recording). Ports gain `ComposeStack.recreate(tag, services)`, `ComposeStack.runCapture(tag,
service, command): OpsResult<{ code; stdout }>`, `ClusterDb.select(database, sql)`, `PhoneHost.restart()`. Paths (root,
0700 directories, 0600 files): `/var/lib/jeeta/soak/current.json`, `/var/lib/jeeta/soak/<YYYYMMDD-HHMM>/samples/<YYYYMMDDTHHMM>.json`,
`/var/lib/jeeta/drills/power-loss.armed`, `/var/lib/jeeta/drills/power-loss-<YYYYMMDDTHHMMSS>.json`. Units:
`jeeta-soak-sample.service` + `.timer` (every minute; a no-op without a running soak) and `jeeta-power-drill.service`
(enabled, oneshot at boot, `ConditionPathExists=/var/lib/jeeta/drills/power-loss.armed`). None is a host job of §9.4 (no
status file; the soak and the drills report through their own records).

**C14-10 — §12 evidence of the owner's drills:** each drill, soak and alert review the owner runs is recorded in
`docs/v2/drills/<YYYY-MM-DD>-<power-loss|clean-machine|soak|alert-review|hardware-checks|key-rotation>.md`: the `jeeta-ops` report
verbatim plus the owner's observations — ids, codes, counts and times only (spec §10.6: no address, number, customer
text, screenshot or UI dump).

**C14-11 — D282 amended (only under Task 21, `D-CAP-MIN-LEVEL` below 78):** `CHARGE_CAP_GUARD_PCT` = the recorded
`D-CAP-MIN-LEVEL` minus 2 (the phone sat at that level plugged in at its charge limit; the guard keeps
`monitor.not-charging` quiet there).

---

## File map

| File | Responsibility |
|---|---|
| `docs/v2/contracts.md` (modify) | C14-1 … C14-10 checked present; C14-4's two `recovery.activeRung` metrics added (Task 1); C14-11 applied only under Task 21 |
| `v2/tools/experiments-gate/check-hardening-experiments.mjs` | the experiment gate of this plan (Task 1), over plan 12's `decisions.mjs` |
| `v2/services/phone/test/setup/plan14-gate.spec.ts` | the gate's own test |
| `v2/services/phone/src/application/ports/usb-control.port.ts` | `UsbControl` (C14-1) |
| `v2/services/phone/src/adapters/outbound/host/usb-control.adapter.ts` (+ `.spec.ts`) | `UhubctlSysfsUsbControl`: uhubctl and the sysfs `authorized` file |
| `v2/services/phone/test/fakes/fake-usb-control.fake.ts` | the test double of `UsbControl` |
| `v2/services/phone/src/domain/recovery/ladder.ts` (+ `.spec.ts`) | the pure ladder: triggers, rungs, waits, quiet windows, human states |
| `v2/services/phone/src/application/use-cases/device-recover.use-case.ts` and `recover-device-job.use-case.ts` (replace; one class each, D293), `device-recover.use-case.spec.ts` (modify), `device-recover-l3.spec.ts` | the four L3 rungs, the daily reboot cap, the reasons of C14-3 |
| `v2/services/phone/src/application/device/recovery-ladder.ts` (+ `.spec.ts`) | `RecoveryLadder`: the ladder over time, its metrics (C14-4) |
| `v2/services/phone/src/composition/{config,messaging,checks,wiring,cli}.ts` (modify), `v2/deploy/env/phone.env.example` (modify) | `PHONE_RECOVERY_REBOOT`, the ticker, the device-check metrics, the adapter, `usb locate` |
| `v2/services/phone/test/component/recovery-ladder.component.spec.ts` | the ladder in the running service (Postgres, bus, faked device) |
| `v2/services/phone/src/domain/recovery/usb-topology.ts`, `adapters/outbound/host/sysfs-usb-topology.adapter.ts`, `adapters/inbound/cli/usb-locate.command.ts` (+ specs) | `jeeta-phone usb locate` (C14-5) |
| `v2/deploy/host/phone/{install,uninstall}-phone-host.sh` (modify), `v2/services/phone/test/deploy/usb-hub.spec.ts` | uhubctl ≥ 2.5.0; removal of the operator's hub rule |
| `v2/services/phone/jest.emulator-reboot.config.cjs`, `test/emulator-reboot/recovery-rungs.emulator.spec.ts`, `package.json` (modify), `test/emulator/run-lane.sh` (modify) | the rungs that take the emulator away, run last in the emulator lane |
| `v2/console/src/phone/phone-labels.ts`, `v2/console/src/core/error-text.ts` (modify) | the texts of the new refusal reasons |
| `v2/libs/persistence-pg/src/rewrap.ts` (+ `.spec.ts`), `src/index.ts` (modify) | the shared re-seal routine (C14-7) |
| `v2/tests/libs-contract/test/rewrap-sealed-columns.contract.spec.ts` | its SQL on a real PostgreSQL 16 |
| `v2/services/{auth,mail,monitor}/src/composition/cli.ts`, `test/component/rewrap-secrets.component.spec.ts` | `rewrap-secrets [--check|--verify]` per sealing service (C14-8) |
| `v2/deploy/ops/src/application/ports.ts`, `src/adapters/{docker,host-tools}.ts`, `test/unit/fake-machine.ts` (modify), `src/adapters/hardening-adapters.spec.ts` | the four port methods of C14-9 |
| `v2/deploy/ops/src/application/rotate-key.use-case.ts` (+ spec) | `jeeta-ops secrets rotate` |
| `v2/deploy/ops/src/domain/alert-review.ts`, `src/application/alert-review.use-case.ts` (+ specs) | `jeeta-ops alert-review` |
| `v2/deploy/ops/src/domain/soak.ts`, `src/application/soak.use-case.ts` (+ specs), `test/unit/hardening-fixtures.ts` | `jeeta-ops soak` |
| `v2/deploy/ops/src/domain/power-drill.ts`, `src/application/power-drill.use-case.ts` (+ spec) | `jeeta-ops power-drill` |
| `v2/deploy/ops/src/application/verify-restore.use-case.ts` (+ spec) | `jeeta-ops verify-restore` |
| `v2/deploy/ops/src/composition/{cli,config}.ts`, `test/unit/runbooks.spec.ts` (modify) | the commands, `HOST_PATHS.soak`/`drills` |
| `v2/deploy/systemd/jeeta-soak-sample.{service,timer}`, `jeeta-power-drill.service`, `v2/deploy/host/{host-files.txt,install-host.sh,uninstall-host.sh}` (modify), `v2/deploy/ops/test/unit/{host-install,hardening-units,hardening-cli}.spec.ts` | the units, their install and the command line |
| `v2/docs/runbooks/{secret-key-rotation,alert-tuning,soak-test,power-loss-drill,clean-machine-drill,phone-recovery,mailbox-connect,app-update-window,account-restriction,official-api-migration,erasure-request,README}.md`, `incident-response.md` (modify), `v2/deploy/ops/test/unit/runbook-set.spec.ts` | the runbooks of this plan, the erasure request of spec §10.4 and the §12.8 index |
| `v2/services/phone/src/domain/device/charging.ts`, `test/setup/plan14-charge-guard.spec.ts` | only under Task 21 |
| `v2/deploy/env/phone.env.example`, `test/setup/plan14-reboot.spec.ts` | only under Task 22 |
| `docs/v2/drills/*.md` | the owner's evidence (Task 25) |

### Task 1: Branch, the experiment gate and the contract additions

**Files:**
- Create: `v2/tools/experiments-gate/check-hardening-experiments.mjs`
- Test: `v2/services/phone/test/setup/plan14-gate.spec.ts`
- Modify: `docs/v2/contracts.md` (C14-1 … C14-10 checked present; C14-4's two `recovery.activeRung` metrics added)

**Interfaces:**
- Consumes: `decisionOf(doc: string, key: string): string` (`'—'` while unrecorded; the newest recorded decision line wins, a later real value over an earlier `not-run`, else the decision table's "Recorded value" cell) and `readExperimentsDoc(): string` (reads `docs/v2/device-experiments.md`, or the file `DEVICE_EXPERIMENTS_MD` names) from plan 12 Task 1 — `v2/tools/experiments-gate/decisions.mjs`; `docs/v2/device-experiments.md` (plan 05 Task 26: decision table rows `| \`D-…\` | <set by> | <values> | <decides> | <read by> | <recorded value> |` and the experiment's decision lines `- \`D-…\`: \`<value>\``), the five keys plan 05's experiment `cap` records for plan 14: `D-CHARGE-CAP-HOLDS`, `D-CAP-BATTERY-STATUS`, `D-CAP-MIN-LEVEL`, `D-ADB-AUTH-AFTER-REBOOT`, `D-ADB-AUTH-72H`; `pnpm contracts:check` (plan 01a A8).
- Produces: branch `feat/v2-14-hardening`; `node tools/experiments-gate/check-hardening-experiments.mjs` (reads the file `DEVICE_EXPERIMENTS_MD` names when it is set — the gate's own test) — one `BRANCH <key> <value>` line per key, one `TASK <n> <why>` line per contingency task the values switch on (21–24), exit 1 while a key is `—`; Tasks 21 and 22 read their recorded value through this gate's `BRANCH` line, never through a reader of their own (D337).

- [ ] **Step 0: Branch (PLAN-RULES 17)**

Run from the repository root (plans 01a–13 are merged into `main`):

```bash
git switch main && git pull --ff-only && git switch -c feat/v2-14-hardening
```

Expected: `Switched to a new branch 'feat/v2-14-hardening'`.

- [ ] **Step 1: Write the failing test**

`v2/services/phone/test/setup/plan14-gate.spec.ts`:

```ts
// v2/services/phone/test/setup/plan14-gate.spec.ts — plan 14's experiment gate (PLAN-RULES 17) on synthetic documents,
// read through plan 12's shared decisions.mjs (DEVICE_EXPERIMENTS_MD points it at the synthetic copy; D337).
import { spawnSync } from 'node:child_process';
import { mkdtempSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

const GATE = join(__dirname, '..', '..', '..', '..', 'tools', 'experiments-gate', 'check-hardening-experiments.mjs');
const dir = mkdtempSync(join(tmpdir(), 'jeeta-gate-'));
const row = (key: string, recorded: string): string => `| \`${key}\` | cap | values | decides | plan 14 | ${recorded} |`;
function gate(doc: string): { code: number | null; lines: string[] } {
  const file = join(dir, `${String(Math.random()).slice(2)}.md`);
  writeFileSync(file, doc);
  const r = spawnSync(process.execPath, [GATE], { env: { ...process.env, DEVICE_EXPERIMENTS_MD: file }, encoding: 'utf8' });
  return { code: r.status, lines: r.stdout.trim().split('\n') };
}
const TABLE = (v: Record<string, string>): string => ['| Key | Set by | Values | Decides | Read by | Recorded value |', '|---|---|---|---|---|---|',
  ...['D-CHARGE-CAP-HOLDS', 'D-CAP-BATTERY-STATUS', 'D-CAP-MIN-LEVEL', 'D-ADB-AUTH-AFTER-REBOOT', 'D-ADB-AUTH-72H'].map((k) => row(k, v[k] ?? '—'))].join('\n');

describe('check-hardening-experiments.mjs', () => {
  it('the primary branch: every key recorded, no contingency task, exit 0', () => {
    const r = gate(TABLE({ 'D-CHARGE-CAP-HOLDS': '`yes`', 'D-CAP-BATTERY-STATUS': '`not-charging`', 'D-CAP-MIN-LEVEL': '`79`', 'D-ADB-AUTH-AFTER-REBOOT': '`kept`', 'D-ADB-AUTH-72H': '`kept`' }));
    expect(r).toEqual({ code: 0, lines: ['BRANCH D-CHARGE-CAP-HOLDS yes', 'BRANCH D-CAP-BATTERY-STATUS not-charging', 'BRANCH D-CAP-MIN-LEVEL 79', 'BRANCH D-ADB-AUTH-AFTER-REBOOT kept', 'BRANCH D-ADB-AUTH-72H kept'] });
  });
  it('a decision line wins over the table; each recorded condition names its task', () => {
    const doc = `${TABLE({ 'D-CHARGE-CAP-HOLDS': '`yes`', 'D-CAP-BATTERY-STATUS': '`full`', 'D-CAP-MIN-LEVEL': '`80`', 'D-ADB-AUTH-AFTER-REBOOT': '`kept`', 'D-ADB-AUTH-72H': '`kept`' })}\n\n- \`D-CAP-MIN-LEVEL\`: \`75\`\n- \`D-ADB-AUTH-AFTER-REBOOT\`: \`no-boot\`\n- \`D-CHARGE-CAP-HOLDS\`: \`no\`\n- \`D-ADB-AUTH-72H\`: \`lost\`\n`;
    expect(gate(doc).lines.filter((l) => l.startsWith('TASK'))).toEqual([
      'TASK 21 CHARGE_CAP_GUARD_PCT becomes 73', 'TASK 22 the ladder never reboots this phone (PHONE_RECOVERY_REBOOT=disabled)',
      'TASK 23 the 80 % charge limit does not hold: the owner decides', 'TASK 24 the adb authorisation expires: fix it before the soak',
    ]);
  });
  it('a key still at — stops the plan (exit 1); unread is a value, not a gap', () => {
    const r = gate(TABLE({ 'D-CHARGE-CAP-HOLDS': '`unread`', 'D-CAP-MIN-LEVEL': '`unread`', 'D-ADB-AUTH-AFTER-REBOOT': '`kept`', 'D-ADB-AUTH-72H': '`kept`' }));
    expect(r.code).toBe(1);
    expect(r.lines.slice(-1)).toEqual(["1 key(s) not recorded (D-CAP-BATTERY-STATUS): run plan 05's experiment cap first (runbook phone-setup.md)"]);
  });
  it('an experiment recorded twice: the newer decision line wins (decisions.mjs), never the first one', () => {
    const doc = `${TABLE({ 'D-CHARGE-CAP-HOLDS': '`yes`', 'D-CAP-BATTERY-STATUS': '`full`', 'D-CAP-MIN-LEVEL': '`80`', 'D-ADB-AUTH-AFTER-REBOOT': '`kept`', 'D-ADB-AUTH-72H': '`kept`' })}\n\n## Experiment cap\n- \`D-ADB-AUTH-AFTER-REBOOT\`: \`lost\`\n\n## Experiment cap (again, new cable)\n- \`D-ADB-AUTH-AFTER-REBOOT\`: \`kept\`\n`;
    const r = gate(doc);
    expect(r.code).toBe(0);
    expect(r.lines).toContain('BRANCH D-ADB-AUTH-AFTER-REBOOT kept');
    expect(r.lines.filter((l) => l.startsWith('TASK'))).toEqual([]);
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs test/setup/plan14-gate.spec.ts`
Expected: FAIL — 4 failed; `received.code` is `1` (node prints `Cannot find module '…/check-hardening-experiments.mjs'` on stderr: the script does not exist yet).

- [ ] **Step 3: Write the gate**

`v2/tools/experiments-gate/check-hardening-experiments.mjs`:

```js
#!/usr/bin/env node
// v2/tools/experiments-gate/check-hardening-experiments.mjs — plan 14's gate on docs/v2/device-experiments.md (plan 05
// Task 26, experiment `cap`). Prints `BRANCH <key> <value>` for every key plan 14 reads and `TASK <n> <why>` for every
// contingency task the recorded values switch on; exits 1 while any key is still `—` (run plan 05's `cap` first).
// Every value is read by plan 12's shared decisions.mjs (D337): the newest decision line of the key
// (`- \`D-…\`: \`<value>\``), else the decision table's "Recorded value" cell. DEVICE_EXPERIMENTS_MD names another
// copy of the file (the gate's own test).
import { decisionOf, readExperimentsDoc } from './decisions.mjs';

const doc = readExperimentsDoc();
const KEYS = ['D-CHARGE-CAP-HOLDS', 'D-CAP-BATTERY-STATUS', 'D-CAP-MIN-LEVEL', 'D-ADB-AUTH-AFTER-REBOOT', 'D-ADB-AUTH-72H'];

const values = Object.fromEntries(KEYS.map((k) => [k, decisionOf(doc, k)]));
for (const k of KEYS) console.log(`BRANCH ${k} ${values[k]}`);
const min = Number(values['D-CAP-MIN-LEVEL']);
if (Number.isInteger(min) && min >= 1 && min < 78) console.log(`TASK 21 CHARGE_CAP_GUARD_PCT becomes ${min - 2}`);
if (['lost', 'no-boot'].includes(values['D-ADB-AUTH-AFTER-REBOOT'])) console.log('TASK 22 the ladder never reboots this phone (PHONE_RECOVERY_REBOOT=disabled)');
if (values['D-CHARGE-CAP-HOLDS'] === 'no') console.log('TASK 23 the 80 % charge limit does not hold: the owner decides');
if (values['D-ADB-AUTH-72H'] === 'lost') console.log('TASK 24 the adb authorisation expires: fix it before the soak');
const missing = KEYS.filter((k) => values[k] === '—');
if (missing.length > 0) {
  console.log(`${missing.length} key(s) not recorded (${missing.join(', ')}): run plan 05's experiment cap first (runbook phone-setup.md)`);
  process.exit(1);
}
```

- [ ] **Step 4: Run the test, then the gate on the real record**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs test/setup/plan14-gate.spec.ts`
Expected: `Tests: 4 passed, 4 total`.

Run from `v2/`: `node tools/experiments-gate/check-hardening-experiments.mjs`
Expected: five `BRANCH …` lines and exit 0. If it exits 1, plan 05's experiment `cap` (72 hours on the real phone) has
not been recorded yet: stop here, run it (runbook `v2/docs/runbooks/phone-setup.md`, the experiments section), and start
again. Every `TASK <n> …` line it prints switches on that contingency task of part 3 (each begins with its condition):

| Printed | Task |
|---|---|
| `TASK 21 CHARGE_CAP_GUARD_PCT becomes <n>` (`D-CAP-MIN-LEVEL` a number below 78) | Task 21 |
| `TASK 22 …` (`D-ADB-AUTH-AFTER-REBOOT` = `lost` or `no-boot`) | Task 22 |
| `TASK 23 …` (`D-CHARGE-CAP-HOLDS` = `no`) | Task 23 |
| `TASK 24 …` (`D-ADB-AUTH-72H` = `lost`) | Task 24 |

`D-CAP-BATTERY-STATUS` needs no task: it is read together with `D-CAP-MIN-LEVEL` (the guard of D282 decides whether
"not charging" at the limit pages), and `unread` values change nothing.

- [ ] **Step 5: Check the merged contract additions and add C14-4's two metrics**

C14-1 … C14-10 were merged into `docs/v2/contracts.md` before this plan runs, at these places: C14-1 is the
`// usb-control.port.ts …` block of §6.5(e); C14-2 the `PHONE_RECOVERY_REBOOT` line after `PHONE_USB_SYSFS_DEVICE` in
§6.5(a)'s `PhoneEnvSchema` block (and its comment); C14-3 the paragraph "The automatic ladder (plan 14 C14-3, …)" after
the §6.5(e) trigger table, the `PHONE_RECOVERY_UNAVAILABLE` reasons of the §6.5(c) row of `v2.phone.cmd.device-recover`
and the ANR row of that table, whose waits are those of `RECOVERY_LADDERS` (Task 3: 60 s after `USB_POWER_CYCLE`, 180 s
after `REBOOT_DEVICE`, 30 s for `APPIUM_DOWN`); C14-4 a reference in the `phone.device:<dev>` metric cell of §6.5(f) plus
the paragraph after that table; C14-5 the "Host rules and CLI of the USB rungs" bullet of §6.5(i); C14-6 D186's row;
C14-7 the re-sealing block of §3.4's `@jeeta/persistence-pg` API; C14-8 the `**Key rotation**` paragraph of §9.6;
C14-9 and C14-10 the end of §9.3; C14-11 the **Conditional** paragraph after the §6.5(f) table (D335 — Task 21 applies it).
Check that every one is there.

Run from the repository root:

```bash
for anchor in '// usb-control.port.ts (uhubctl' 'PHONE_RECOVERY_REBOOT: z.enum' 'The automatic ladder (plan 14 C14-3' \
  '`NO_USB_HUB` \| `NO_SYSFS_PATH` \| `REBOOT_DISABLED`, C14-3' 'the ladder runs no RESTART_APP (C14-3)' \
  'metrics of the recovery ladder (plan 14 C14-4' 'Host rules and CLI of the USB rungs (plan 14 C14-5' 'plan 14 C14-6, D317' \
  're-sealing after a key rotation (spec §10.2; plan 14 C14-7' 'plan 14 C14-8' '**Host layout of plan 14** (plan 14 C14-9' \
  "**Evidence of the owner's drills** (plan 14 C14-10" '**Conditional** (D335; plan 14 C14-11'; do
  printf '%s %s\n' "$(grep -cF -- "$anchor" docs/v2/contracts.md)" "$anchor"
done
```

Expected: thirteen lines, each starting with `1`. A `0` means that addition is missing: stop and merge it from this
plan's "Contract additions" at the place named above before going on.

The one part not yet merged is the end of C14-4 (amended 2026-10-03, spec §10.5). In `docs/v2/contracts.md`, in the
paragraph that starts `` `phone.device:<dev>` metrics of the recovery ladder (plan 14 C14-4, D334): ``, replace its end
`` `recovery.rebootEnabled`. Informational: the state and severity of the check do not change. `` (the line breaks
after "the") with:

```markdown
`recovery.rebootEnabled`, `recovery.activeRung` (the rung the ladder started whose quiet window is still open while its
episode lasts — `RESTART_ADB_SERVER`, `USB_REAUTHORIZE`, `USB_POWER_CYCLE` (60 s) or `REBOOT_DEVICE` (180 s) — else
null) and `recovery.activeRungAgeMs` (how long ago that rung started, on the phone's monotonic clock like
`recovery.lastRungAgeMs`; null with no active rung). The monitor's `monitor.device-lost` pauses its 30 s count, for at
most 180 s, while `recovery.activeRung` is `USB_POWER_CYCLE` or `REBOOT_DEVICE` — any other rung, null or an absent
metric pauses nothing (spec §10.5; plan 03). Informational: the state and severity of `phone.device` do not change.
```

Then, from the repository root: `grep -o 'recovery\.activeRung' docs/v2/contracts.md | wc -l`
Expected: `3`.

If the merged document already carried the amendment before this step (the paragraph's end is no longer
`` `recovery.rebootEnabled`. Informational: the state and severity of the check do not change. ``), make no replacement:
run `grep -n 'recovery\.activeRung' docs/v2/contracts.md` and check that the C14-4 paragraph names the metrics
`recovery.activeRung` and `recovery.activeRungAgeMs` and that the monitor pauses `monitor.device-lost` only for the
values `USB_POWER_CYCLE` and `REBOOT_DEVICE`, for at most 180 s (plan 03 reads exactly these names and values). A
different name or value: stop and correct the paragraph to the block above.

Run from `v2/`: `pnpm contracts:check`
Expected: exit 0 (the paragraph is prose; no block extracted under `v2/libs/contracts/src/` changed).

- [ ] **Step 6: Commit**

```bash
cd .. && git add v2/tools/experiments-gate/check-hardening-experiments.mjs v2/services/phone/test/setup/plan14-gate.spec.ts docs/v2/contracts.md \
  && git commit -m "feat(v2-phone): gate plan 14 on the recorded device experiments and complete its contract additions" && cd v2
```

### Task 2: `UsbControl` — the hub's port power and the USB re-authorisation

**Files:**
- Create: `v2/services/phone/src/application/ports/usb-control.port.ts`
- Create: `v2/services/phone/src/adapters/outbound/host/usb-control.adapter.ts`, `v2/services/phone/test/fakes/fake-usb-control.fake.ts`
- Test: `v2/services/phone/src/adapters/outbound/host/usb-control.adapter.spec.ts`

**Interfaces:**
- Consumes: `ProcessRunner` (`run(file, args, { timeoutMs }) → { exitCode, timedOut, spawnError, … }`) from `src/adapters/outbound/adb/process-runner.ts` (plan 05); `domainError`, `err`, `ok`, `Result` from `@jeeta/kernel`; `AppError` from `@jeeta/contracts`; config keys `PHONE_UHUBCTL_BIN`, `PHONE_USB_HUB_LOCATION`, `PHONE_USB_HUB_PORT`, `PHONE_USB_SYSFS_DEVICE` (plan 05).
- Produces: `interface UsbControl { powerCycleAvailable(); reauthorizeAvailable(); powerCycle(); reauthorize() }` (C14-1); `class UhubctlSysfsUsbControl implements UsbControl` with `interface UsbControlOptions { runner; uhubctlBin; hubLocation: string | null; hubPort: number | null; sysfsDevice: string | null; writeText?; sleep?; timeoutMs? }`, `POWER_CYCLE_OFF_SEC = 3`, `REAUTHORIZE_GAP_MS = 2_000`; `class FakeUsbControl` (`hub`, `sysfs`, `failing`, `calls`).

- [ ] **Step 1: Write the failing test**

`v2/services/phone/src/adapters/outbound/host/usb-control.adapter.spec.ts`:

```ts
// v2/services/phone/src/adapters/outbound/host/usb-control.adapter.spec.ts — the two USB rungs (spec §9.5 L3; C14-1).
import type { ProcessResult, ProcessRunner, RunOptions } from '../adb/process-runner';
import { POWER_CYCLE_OFF_SEC, REAUTHORIZE_GAP_MS, UhubctlSysfsUsbControl } from './usb-control.adapter';

const result = (over: Partial<ProcessResult> = {}): ProcessResult => ({
  exitCode: 0, stdout: new Uint8Array(), stderr: '', spawnError: null, timedOut: false, aborted: false, truncated: false, durationMs: 1, ...over,
});
class ScriptRunner implements ProcessRunner {
  readonly calls: Array<{ bin: string; args: readonly string[]; opts: RunOptions }> = [];
  constructor(private readonly answer: ProcessResult = result()) {}
  run(bin: string, args: readonly string[], opts: RunOptions): Promise<ProcessResult> { this.calls.push({ bin, args, opts }); return Promise.resolve(this.answer); }
}
const usb = (o: { runner?: ScriptRunner; location?: string | null; port?: number | null; sysfs?: string | null; writes?: Array<[string, string]>; failWrites?: number; sleeps?: number[] }) => {
  let failures = o.failWrites ?? 0;
  return new UhubctlSysfsUsbControl({
    runner: o.runner ?? new ScriptRunner(), uhubctlBin: '/usr/sbin/uhubctl',
    hubLocation: o.location === undefined ? '1-1.4' : o.location, hubPort: o.port === undefined ? 2 : o.port,
    sysfsDevice: o.sysfs === undefined ? '/sys/bus/usb/devices/1-1.4.2' : o.sysfs,
    writeText: (path, text) => {
      if (failures > 0 && text === '1') { failures--; return Promise.reject(new Error('EBUSY')); }
      o.writes?.push([path, text]);
      return Promise.resolve();
    },
    sleep: (ms) => { o.sleeps?.push(ms); return Promise.resolve(); },
  });
};

describe('UhubctlSysfsUsbControl', () => {
  it('cycles exactly the configured hub port with an argv array: off 3 s, on', async () => {
    const runner = new ScriptRunner();
    expect(await usb({ runner }).powerCycle()).toEqual({ ok: true, value: undefined });
    expect(runner.calls).toHaveLength(1);
    expect(runner.calls[0]?.bin).toBe('/usr/sbin/uhubctl');
    expect(runner.calls[0]?.args).toEqual(['-l', '1-1.4', '-p', '2', '-a', 'cycle', '-d', String(POWER_CYCLE_OFF_SEC)]);
    expect(runner.calls[0]?.opts.timeoutMs).toBe(30_000);
  });

  it('is unavailable — and never spawns — without a hub, with a half configuration or a malformed location', async () => {
    for (const o of [{ location: null }, { port: null }, { location: '1-1;reboot' }, { location: '../1-1' }, { port: 0 }]) {
      const runner = new ScriptRunner();
      const u = usb({ runner, ...o });
      expect(u.powerCycleAvailable()).toBe(false);
      expect(await u.powerCycle()).toMatchObject({ ok: false, error: { code: 'PHONE_RECOVERY_UNAVAILABLE', details: { reason: 'NO_USB_HUB' } } });
      expect(runner.calls).toHaveLength(0);
    }
  });

  it('a uhubctl that fails, times out or cannot start is a retriable COMMON_INTERNAL', async () => {
    for (const answer of [result({ exitCode: 1 }), result({ exitCode: null, timedOut: true }), result({ exitCode: null, spawnError: 'ENOENT' })]) {
      expect(await usb({ runner: new ScriptRunner(answer) }).powerCycle()).toMatchObject({
        ok: false, error: { code: 'COMMON_INTERNAL', retriable: true, details: { step: 'USB_POWER_CYCLE' } },
      });
    }
  });

  it('re-authorises the phone: authorized 0, a 2 s gap, authorized 1', async () => {
    const writes: Array<[string, string]> = [];
    const sleeps: number[] = [];
    expect(await usb({ writes, sleeps }).reauthorize()).toEqual({ ok: true, value: undefined });
    expect(writes).toEqual([['/sys/bus/usb/devices/1-1.4.2/authorized', '0'], ['/sys/bus/usb/devices/1-1.4.2/authorized', '1']]);
    expect(sleeps).toEqual([REAUTHORIZE_GAP_MS]);
  });

  it('keeps trying to write 1 (a de-authorised phone is unusable) and reports a failure after three attempts', async () => {
    const writes: Array<[string, string]> = [];
    expect(await usb({ writes, failWrites: 2 }).reauthorize()).toEqual({ ok: true, value: undefined });
    expect(writes.map((w) => w[1])).toEqual(['0', '1']);
    expect(await usb({ failWrites: 3 }).reauthorize()).toMatchObject({ ok: false, error: { code: 'COMMON_INTERNAL', details: { step: 'USB_REAUTHORIZE', phase: 'authorize' } } });
  });

  it('is unavailable without a sysfs path, or with one outside /sys/bus/usb/devices or naming an interface', async () => {
    for (const sysfs of [null, '/tmp/authorized', '/sys/bus/usb/devices/1-1.4.2:1.0', '/sys/bus/usb/devices/../../power']) {
      const writes: Array<[string, string]> = [];
      const u = usb({ sysfs, writes });
      expect(u.reauthorizeAvailable()).toBe(false);
      expect(await u.reauthorize()).toMatchObject({ ok: false, error: { code: 'PHONE_RECOVERY_UNAVAILABLE', details: { reason: 'NO_SYSFS_PATH' } } });
      expect(writes).toEqual([]);
    }
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/adapters/outbound/host/usb-control.adapter.spec.ts`
Expected: FAIL — `Cannot find module './usb-control.adapter'`.

- [ ] **Step 3: Write the port, the adapter and the fake**

`v2/services/phone/src/application/ports/usb-control.port.ts`:

```ts
// v2/services/phone/src/application/ports/usb-control.port.ts — contracts §6.5(e) with Contract addition C14-1 (plan 14).
import type { Result } from '@jeeta/kernel';
import type { AppError } from '@jeeta/contracts';

/** The two USB rungs of the recovery ladder (spec §9.5 L3): a power cycle of the phone's port on a hub with per-port
 *  power switching (spec §12.2, `uhubctl`), and a de-/re-authorisation of the phone's USB device (sysfs `authorized`).
 *  Neither is available until the operator configured it (runbook phone-recovery.md, `jeeta-phone usb locate`). */
export interface UsbControl {
  /** PHONE_USB_HUB_LOCATION and PHONE_USB_HUB_PORT are both set and well formed. */
  powerCycleAvailable(): boolean;
  /** PHONE_USB_SYSFS_DEVICE is set and well formed. */
  reauthorizeAvailable(): boolean;
  /** `uhubctl -l <location> -p <port> -a cycle -d 3`: the port's power off for 3 s, then on. */
  powerCycle(): Promise<Result<void, AppError>>;
  /** Writes "0", waits 2 s, writes "1" to `<sysfs device>/authorized`. */
  reauthorize(): Promise<Result<void, AppError>>;
}
```

`v2/services/phone/src/adapters/outbound/host/usb-control.adapter.ts`:

```ts
// v2/services/phone/src/adapters/outbound/host/usb-control.adapter.ts — UsbControl over uhubctl and sysfs (spec §9.5 L3,
// §12.1 "çoklayıcı güç döngüsü için udev kuralları"; contracts §6.5(e) with C14-1). uhubctl runs through the phone's one
// ProcessRunner (an argv array, never a shell); the udev rules of runbook phone-recovery.md make the hub's per-port
// `disable` files and the phone's `authorized` attribute writable by user jeeta-phone, so neither needs root.
import { writeFile } from 'node:fs/promises';
import { domainError, err, ok, type Result } from '@jeeta/kernel';
import type { AppError } from '@jeeta/contracts';
import type { UsbControl } from '../../../application/ports/usb-control.port';
import type { ProcessRunner } from '../adb/process-runner';

/** Seconds the port stays off (C14-1: "off 3 s, on"). */
export const POWER_CYCLE_OFF_SEC = 3;
/** Between `authorized` 0 and 1. */
export const REAUTHORIZE_GAP_MS = 2_000;
/** uhubctl locations: a bus number ("3") or a hub path ("3-2", "1-1.4"). */
const LOCATION_RE = /^[0-9]+(?:-[0-9]+(?:\.[0-9]+)*)?$/;
/** A USB device of the sysfs bus view ("/sys/bus/usb/devices/3-2.4"), never an interface ("3-2.4:1.0"). */
const SYSFS_DEVICE_RE = /^\/sys\/bus\/usb\/devices\/[0-9]+-[0-9]+(?:\.[0-9]+)*$/;

export interface UsbControlOptions {
  runner: ProcessRunner;
  uhubctlBin: string;
  hubLocation: string | null;
  hubPort: number | null;
  sysfsDevice: string | null;
  /** Tests replace the sysfs write and the wait; production writes the file and sleeps on a timer. */
  writeText?: (path: string, text: string) => Promise<void>;
  sleep?: (ms: number) => Promise<void>;
  timeoutMs?: number;
}

export class UhubctlSysfsUsbControl implements UsbControl {
  private readonly location: string | null;
  private readonly port: number | null;
  private readonly sysfs: string | null;
  private readonly writeText: (path: string, text: string) => Promise<void>;
  private readonly sleep: (ms: number) => Promise<void>;

  constructor(private readonly o: UsbControlOptions) {
    const portOk = o.hubPort !== null && Number.isInteger(o.hubPort) && o.hubPort >= 1 && o.hubPort <= 32;
    const locationOk = o.hubLocation !== null && LOCATION_RE.test(o.hubLocation);
    // A malformed setting makes the rung unavailable (the ladder skips it) instead of crashing the service at start.
    this.location = locationOk && portOk ? o.hubLocation : null;
    this.port = locationOk && portOk ? o.hubPort : null;
    this.sysfs = o.sysfsDevice !== null && SYSFS_DEVICE_RE.test(o.sysfsDevice) ? o.sysfsDevice : null;
    this.writeText = o.writeText ?? ((path, text) => writeFile(path, text, 'utf8'));
    this.sleep = o.sleep ?? ((ms) => new Promise<void>((resolve) => setTimeout(resolve, ms)));
  }

  powerCycleAvailable(): boolean {
    return this.location !== null && this.port !== null;
  }

  reauthorizeAvailable(): boolean {
    return this.sysfs !== null;
  }

  async powerCycle(): Promise<Result<void, AppError>> {
    if (this.location === null || this.port === null) {
      return err(domainError('PHONE_RECOVERY_UNAVAILABLE', 'no power-switching USB hub is configured', { details: { reason: 'NO_USB_HUB' } }));
    }
    const r = await this.o.runner.run(this.o.uhubctlBin, ['-l', this.location, '-p', String(this.port), '-a', 'cycle', '-d', String(POWER_CYCLE_OFF_SEC)], {
      timeoutMs: this.o.timeoutMs ?? 30_000,
    });
    if (r.exitCode === 0 && !r.timedOut && r.spawnError === null) return ok(undefined);
    return err(domainError('COMMON_INTERNAL', `uhubctl did not cycle the port (exit ${String(r.exitCode)})`, {
      retriable: true, details: { step: 'USB_POWER_CYCLE', exitCode: r.exitCode, timedOut: r.timedOut, spawnFailed: r.spawnError !== null },
    }));
  }

  async reauthorize(): Promise<Result<void, AppError>> {
    if (this.sysfs === null) {
      return err(domainError('PHONE_RECOVERY_UNAVAILABLE', 'the phone USB device path is not configured', { details: { reason: 'NO_SYSFS_PATH' } }));
    }
    const file = `${this.sysfs}/authorized`;
    try {
      await this.writeText(file, '0');
    } catch (e) {
      return err(domainError('COMMON_INTERNAL', 'cannot de-authorise the phone USB device', { retriable: true, details: { step: 'USB_REAUTHORIZE', phase: 'deauthorize', cause: e instanceof Error ? e.name : 'unknown' } }));
    }
    await this.sleep(REAUTHORIZE_GAP_MS);
    // The device is unusable until "1" lands: try three times before giving up.
    let last: unknown = null;
    for (let i = 0; i < 3; i++) {
      try {
        await this.writeText(file, '1');
        return ok(undefined);
      } catch (e) {
        last = e;
        await this.sleep(1_000);
      }
    }
    return err(domainError('COMMON_INTERNAL', 'cannot re-authorise the phone USB device', { retriable: true, details: { step: 'USB_REAUTHORIZE', phase: 'authorize', cause: last instanceof Error ? last.name : 'unknown' } }));
  }
}
```

`v2/services/phone/test/fakes/fake-usb-control.fake.ts`:

```ts
// v2/services/phone/test/fakes/fake-usb-control.fake.ts — the UsbControl double of plan 14 (no hub, no sysfs).
import { domainError, err, ok, type Result } from '@jeeta/kernel';
import type { AppError } from '@jeeta/contracts';
import type { UsbControl } from '../../src/application/ports/usb-control.port';

export class FakeUsbControl implements UsbControl {
  hub = true;
  sysfs = true;
  failing = false;
  readonly calls: Array<'powerCycle' | 'reauthorize'> = [];
  powerCycleAvailable(): boolean { return this.hub; }
  reauthorizeAvailable(): boolean { return this.sysfs; }
  powerCycle(): Promise<Result<void, AppError>> { this.calls.push('powerCycle'); return Promise.resolve(this.answer()); }
  reauthorize(): Promise<Result<void, AppError>> { this.calls.push('reauthorize'); return Promise.resolve(this.answer()); }
  private answer(): Result<void, AppError> {
    return this.failing ? err(domainError('COMMON_INTERNAL', 'fake USB failure', { retriable: true })) : ok(undefined);
  }
}
```

- [ ] **Step 4: Run it and see it pass**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/adapters/outbound/host/usb-control.adapter.spec.ts && pnpm exec tsc -b services/phone`
Expected: `Tests: 6 passed, 6 total`; `tsc -b` prints nothing.

- [ ] **Step 5: Commit**

```bash
cd .. && git add v2/services/phone/src/application/ports/usb-control.port.ts v2/services/phone/src/adapters/outbound/host/usb-control.adapter.ts \
  v2/services/phone/src/adapters/outbound/host/usb-control.adapter.spec.ts v2/services/phone/test/fakes/fake-usb-control.fake.ts \
  && git commit -m "feat(v2-phone): power-cycle the phone's hub port with uhubctl and re-authorise its USB device" && cd v2
```

### Task 3: The ladder as a pure function

**Files:**
- Create: `v2/services/phone/src/domain/recovery/ladder.ts`
- Test: `v2/services/phone/src/domain/recovery/ladder.spec.ts`

**Interfaces:**
- Consumes: `DeviceState` (`'absent' | 'unauthorized' | 'offline' | 'online' | 'ready'`), `RecoveryRung` from `@jeeta/contracts` (plan 05/11, contracts §6.5).
- Produces: `type LadderTrigger = 'DEVICE_LOST' | 'DEVICE_NOT_READY' | 'APPIUM_DOWN'`, `type HumanReason = 'UNAUTHORIZED' | 'THERMAL' | 'BATTERY_LOW'`, `interface LadderRungDef { rung; waitMs; quietMs }`, `RECOVERY_LADDERS`, `interface LadderObservation { nowMs; device: { state; stateSinceMs } | null; uiDownSinceMs; appiumDownSinceMs; human }`, `interface LadderState { episode; quietUntilMs; lastRung; lastRecovered }`, `INITIAL_LADDER_STATE`, `type LadderDecision` (`idle` | `human{reason}` | `wait{trigger, untilMs}` | `run{trigger, rung}` | `exhausted{trigger}`), `currentTrigger(obs)`, `isHealthy(obs)`, `stepLadder(state, obs): { state; decision }`, `afterRung(state, 'started' | 'skipped', nowMs)`, `activeRung(state, nowMs): { rung: RecoveryRung; atMs: number } | null` (the rung whose quiet window is open while its episode lasts — C14-4 `recovery.activeRung`, read by the monitor's device-lost grace, spec §10.5), `interface RungFacts { powerCycle; reauthorize; reboot }`, `rungAvailable(rung, facts)`.

- [ ] **Step 1: Write the failing test**

`v2/services/phone/src/domain/recovery/ladder.spec.ts`:

```ts
// v2/services/phone/src/domain/recovery/ladder.spec.ts — spec §9.5 L3, contracts §6.5(e) "Self-healing" (C14-3).
import type { DeviceState } from '@jeeta/contracts';
import {
  activeRung, afterRung, currentTrigger, INITIAL_LADDER_STATE, RECOVERY_LADDERS, rungAvailable, stepLadder,
  type LadderDecision, type LadderObservation, type LadderState,
} from './ladder';

const obs = (nowMs: number, state: DeviceState | null, over: Partial<LadderObservation> = {}): LadderObservation => ({
  nowMs, device: state === null ? null : { state, stateSinceMs: 0 }, uiDownSinceMs: null, appiumDownSinceMs: null, human: null, ...over,
});

/** Drives the ladder like the 1 s ticker: every `run` is reported as started (or skipped when `skip` says so). */
function drive(from: LadderState, until: number, at: (t: number) => LadderObservation, skip: (rung: string) => boolean = () => false) {
  let state = from;
  const runs: Array<[number, string]> = [];
  let last: LadderDecision = { kind: 'idle' };
  for (let t = 0; t <= until; t += 1_000) {
    const r = stepLadder(state, at(t));
    state = r.state;
    last = r.decision;
    if (r.decision.kind === 'run') {
      runs.push([t, r.decision.rung]);
      state = afterRung(state, skip(r.decision.rung) ? 'skipped' : 'started', t);
    }
  }
  return { state, runs, last };
}

describe('currentTrigger', () => {
  it('a lost device triggers after 10 s, an online-not-ready one after 60 s, a down UI after 60 s, a down Appium after 15 s', () => {
    expect(currentTrigger(obs(9_999, 'absent'))).toBeNull();
    expect(currentTrigger(obs(10_000, 'absent'))).toBe('DEVICE_LOST');
    expect(currentTrigger(obs(10_000, 'offline'))).toBe('DEVICE_LOST');
    expect(currentTrigger(obs(59_999, 'online'))).toBeNull();
    expect(currentTrigger(obs(60_000, 'online'))).toBe('DEVICE_NOT_READY');
    expect(currentTrigger(obs(60_000, 'ready', { uiDownSinceMs: 0 }))).toBe('DEVICE_NOT_READY');
    expect(currentTrigger(obs(15_000, 'ready', { appiumDownSinceMs: 0 }))).toBe('APPIUM_DOWN');
    expect(currentTrigger(obs(70_000, 'ready', { appiumDownSinceMs: 0, uiDownSinceMs: 0 }))).toBe('DEVICE_NOT_READY');
    expect(currentTrigger(obs(99_000, 'ready'))).toBeNull();
    expect(currentTrigger(obs(99_000, null))).toBeNull();
  });
});

describe('stepLadder', () => {
  it('a lost phone walks RECONNECT_ADB → RESTART_ADB_SERVER → USB_REAUTHORIZE → USB_POWER_CYCLE with the waits, then stays exhausted', () => {
    const r = drive(INITIAL_LADDER_STATE, 400_000, (t) => obs(t, 'absent'));
    expect(r.runs).toEqual([[10_000, 'RECONNECT_ADB'], [40_000, 'RESTART_ADB_SERVER'], [70_000, 'USB_REAUTHORIZE'], [100_000, 'USB_POWER_CYCLE']]);
    expect(r.last).toEqual({ kind: 'exhausted', trigger: 'DEVICE_LOST' });
  });

  it('an unavailable rung is skipped at once, not waited for', () => {
    const r = drive(INITIAL_LADDER_STATE, 200_000, (t) => obs(t, 'offline'), (rung) => rung === 'USB_REAUTHORIZE' || rung === 'USB_POWER_CYCLE');
    expect(r.runs).toEqual([[10_000, 'RECONNECT_ADB'], [40_000, 'RESTART_ADB_SERVER'], [70_000, 'USB_REAUTHORIZE'], [71_000, 'USB_POWER_CYCLE']]);
    expect(r.last).toEqual({ kind: 'exhausted', trigger: 'DEVICE_LOST' });
  });

  it('a phone that is online but never ready walks WAKE_SCREEN → RESTART_UI_AUTOMATION → RESTART_APPIUM_SERVER → REBOOT_DEVICE', () => {
    const r = drive(INITIAL_LADDER_STATE, 200_000, (t) => obs(t, 'online'));
    expect(r.runs).toEqual([[60_000, 'WAKE_SCREEN'], [75_000, 'RESTART_UI_AUTOMATION'], [105_000, 'RESTART_APPIUM_SERVER'], [135_000, 'REBOOT_DEVICE']]);
  });

  it('a device lost during the reboot quiet window opens no new episode; after 180 s it does', () => {
    const before = drive(INITIAL_LADDER_STATE, 135_000, (t) => obs(t, 'online'));
    expect(before.runs.at(-1)).toEqual([135_000, 'REBOOT_DEVICE']);
    let state = before.state;
    const lost = (t: number): LadderObservation => obs(t, 'absent', { device: { state: 'absent', stateSinceMs: 136_000 } });
    for (let t = 136_000; t < 315_000; t += 1_000) {
      const r = stepLadder(state, lost(t));
      state = r.state;
      expect(r.decision.kind).toBe('wait');
    }
    const after = stepLadder(state, lost(315_000));
    expect(after.decision).toEqual({ kind: 'run', trigger: 'DEVICE_LOST', rung: 'RECONNECT_ADB' });
  });

  it('a phone that comes back ends the episode and records it as recovered; the next loss starts from the first rung', () => {
    const lost = drive(INITIAL_LADDER_STATE, 45_000, (t) => obs(t, 'absent'));
    expect(lost.runs.map((x) => x[1])).toEqual(['RECONNECT_ADB', 'RESTART_ADB_SERVER']);
    const back = stepLadder(lost.state, obs(150_000, 'ready'));
    expect(back.decision).toEqual({ kind: 'idle' });
    expect(back.state.episode).toBeNull();
    expect(back.state.lastRecovered).toEqual({ trigger: 'DEVICE_LOST', atMs: 150_000 });
    const again = stepLadder(back.state, obs(200_000, 'absent', { device: { state: 'absent', stateSinceMs: 190_000 } }));
    expect(again.decision).toEqual({ kind: 'run', trigger: 'DEVICE_LOST', rung: 'RECONNECT_ADB' });
  });

  it('unauthorized, a hot phone and a nearly empty battery go to a human: no rung, ever', () => {
    expect(stepLadder(INITIAL_LADDER_STATE, obs(99_000, 'unauthorized')).decision).toEqual({ kind: 'human', reason: 'UNAUTHORIZED' });
    expect(stepLadder(INITIAL_LADDER_STATE, obs(99_000, 'online', { human: 'THERMAL' })).decision).toEqual({ kind: 'human', reason: 'THERMAL' });
    expect(stepLadder(INITIAL_LADDER_STATE, obs(99_000, 'absent', { human: 'BATTERY_LOW' })).decision).toEqual({ kind: 'human', reason: 'BATTERY_LOW' });
    const r = drive(INITIAL_LADDER_STATE, 600_000, (t) => obs(t, 'online', { human: 'THERMAL' }));
    expect(r.runs).toEqual([]);
  });

  it('a stuck Appium restarts its server once; a worse condition replaces the episode', () => {
    const r = drive(INITIAL_LADDER_STATE, 100_000, (t) => obs(t, 'ready', { appiumDownSinceMs: 0 }));
    expect(r.runs).toEqual([[15_000, 'RESTART_APPIUM_SERVER']]);
    expect(r.last).toEqual({ kind: 'exhausted', trigger: 'APPIUM_DOWN' });
    const worse = stepLadder(r.state, obs(101_000, 'absent', { device: { state: 'absent', stateSinceMs: 90_000 } }));
    expect(worse.decision).toEqual({ kind: 'run', trigger: 'DEVICE_LOST', rung: 'RECONNECT_ADB' });
  });

  it('has the rung order and waits of contracts §6.5(e)', () => {
    expect(RECOVERY_LADDERS.DEVICE_LOST.rungs.map((r) => [r.rung, r.waitMs])).toEqual([
      ['RECONNECT_ADB', 30_000], ['RESTART_ADB_SERVER', 30_000], ['USB_REAUTHORIZE', 30_000], ['USB_POWER_CYCLE', 60_000],
    ]);
    expect(RECOVERY_LADDERS.DEVICE_NOT_READY.rungs.map((r) => [r.rung, r.waitMs])).toEqual([
      ['WAKE_SCREEN', 15_000], ['RESTART_UI_AUTOMATION', 30_000], ['RESTART_APPIUM_SERVER', 30_000], ['REBOOT_DEVICE', 180_000],
    ]);
  });
});

describe('activeRung (C14-4: what the device-lost grace of the monitor reads, spec §10.5)', () => {
  it('is the started rung while its quiet window runs and its episode lasts; a rung that takes nothing away is never active', () => {
    const before = drive(INITIAL_LADDER_STATE, 135_000, (t) => obs(t, 'online'));
    expect(activeRung(before.state, 135_000)).toEqual({ rung: 'REBOOT_DEVICE', atMs: 135_000 });
    expect(activeRung(before.state, 314_999)).toEqual({ rung: 'REBOOT_DEVICE', atMs: 135_000 });
    expect(activeRung(before.state, 315_000)).toBeNull();                       // 180 s: the grace never lasts longer
    const lost = drive(INITIAL_LADDER_STATE, 100_000, (t) => obs(t, 'absent'));
    expect(activeRung(lost.state, 159_999)).toEqual({ rung: 'USB_POWER_CYCLE', atMs: 100_000 });
    expect(activeRung(lost.state, 160_000)).toBeNull();
    const first = drive(INITIAL_LADDER_STATE, 10_000, (t) => obs(t, 'absent'));
    expect(activeRung(first.state, 10_500)).toBeNull();                         // RECONNECT_ADB has no quiet window
    const back = stepLadder(before.state, obs(200_000, 'ready'));
    expect(activeRung(back.state, 200_000)).toBeNull();                         // healthy again: the episode is over
  });
});

describe('rungAvailable', () => {
  it('the USB rungs need their configuration; the reboot rung can be switched off; the rest always run', () => {
    const none = { powerCycle: false, reauthorize: false, reboot: false };
    expect(rungAvailable('USB_POWER_CYCLE', none)).toBe(false);
    expect(rungAvailable('USB_REAUTHORIZE', none)).toBe(false);
    expect(rungAvailable('REBOOT_DEVICE', none)).toBe(false);
    expect(rungAvailable('RESTART_ADB_SERVER', none)).toBe(true);
    expect(rungAvailable('USB_POWER_CYCLE', { ...none, powerCycle: true })).toBe(true);
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/domain/recovery/ladder.spec.ts`
Expected: FAIL — `Cannot find module './ladder'`.

- [ ] **Step 3: Write the ladder**

`v2/services/phone/src/domain/recovery/ladder.ts`:

```ts
// v2/services/phone/src/domain/recovery/ladder.ts — the automatic recovery ladder (spec §9.5 L3; contracts §6.5(e)
// "Self-healing" with C14-3): which rung the phone runs next, as a pure function of what it observes. Every time is the
// monotonic clock of one process (spec §6.4).
import type { DeviceState, RecoveryRung } from '@jeeta/contracts';

export type LadderTrigger = 'DEVICE_LOST' | 'DEVICE_NOT_READY' | 'APPIUM_DOWN';
export type HumanReason = 'UNAUTHORIZED' | 'THERMAL' | 'BATTERY_LOW';
/** `waitMs`: how long the ladder waits after the rung before it tries the next one. `quietMs`: how long after the rung a
 *  lost device opens no new episode (the rung itself takes the device away: a restarted adb server drops the transport,
 *  a re-authorised or power-cycled port re-enumerates, a rebooted phone disappears). */
export interface LadderRungDef { rung: RecoveryRung; waitMs: number; quietMs: number }
export interface LadderDef { afterMs: number; rungs: readonly LadderRungDef[] }

/** Contracts §6.5(e) "Self-healing" (C14-3). The trigger order is the priority order. */
export const RECOVERY_LADDERS: Readonly<Record<LadderTrigger, LadderDef>> = {
  DEVICE_LOST: { afterMs: 10_000, rungs: [
    { rung: 'RECONNECT_ADB', waitMs: 30_000, quietMs: 0 },
    { rung: 'RESTART_ADB_SERVER', waitMs: 30_000, quietMs: 30_000 },
    { rung: 'USB_REAUTHORIZE', waitMs: 30_000, quietMs: 30_000 },
    { rung: 'USB_POWER_CYCLE', waitMs: 60_000, quietMs: 60_000 },
  ] },
  DEVICE_NOT_READY: { afterMs: 60_000, rungs: [
    { rung: 'WAKE_SCREEN', waitMs: 15_000, quietMs: 0 },
    { rung: 'RESTART_UI_AUTOMATION', waitMs: 30_000, quietMs: 0 },
    { rung: 'RESTART_APPIUM_SERVER', waitMs: 30_000, quietMs: 0 },
    { rung: 'REBOOT_DEVICE', waitMs: 180_000, quietMs: 180_000 },
  ] },
  APPIUM_DOWN: { afterMs: 15_000, rungs: [{ rung: 'RESTART_APPIUM_SERVER', waitMs: 30_000, quietMs: 0 }] },
};

export interface LadderObservation {
  nowMs: number;
  /** The supervised device, null before one was adopted. `stateSinceMs`: when this state was first seen. */
  device: { state: DeviceState; stateSinceMs: number } | null;
  /** Since when the UI backends are both down (or the K2 screen read fails); null while they work. */
  uiDownSinceMs: number | null;
  /** Since when the phone.appium-server check is down; null while it is up. */
  appiumDownSinceMs: number | null;
  /** Spec §9.5: unauthorized, thermal ≥ moderate and battery ≤ 20 % go to a human, no rung. */
  human: HumanReason | null;
}

export interface LadderEpisode { trigger: LadderTrigger; startedAtMs: number; next: number; dueAtMs: number }
export interface LadderState {
  episode: LadderEpisode | null;
  quietUntilMs: number;
  lastRung: { rung: RecoveryRung; atMs: number } | null;
  /** The last episode that ended because its condition cleared (shown on the board). */
  lastRecovered: { trigger: LadderTrigger; atMs: number } | null;
}
export const INITIAL_LADDER_STATE: LadderState = { episode: null, quietUntilMs: 0, lastRung: null, lastRecovered: null };

export type LadderDecision =
  | { kind: 'idle' }
  | { kind: 'human'; reason: HumanReason }
  | { kind: 'wait'; trigger: LadderTrigger | null; untilMs: number }
  | { kind: 'run'; trigger: LadderTrigger; rung: RecoveryRung }
  | { kind: 'exhausted'; trigger: LadderTrigger };

/** The condition that holds long enough to start (or keep) a ladder, by priority; null when the phone is healthy. */
export function currentTrigger(obs: LadderObservation): LadderTrigger | null {
  const d = obs.device;
  if (d === null) return null;
  const held = (since: number | null, ms: number): boolean => since !== null && obs.nowMs - since >= ms;
  if ((d.state === 'absent' || d.state === 'offline') && held(d.stateSinceMs, RECOVERY_LADDERS.DEVICE_LOST.afterMs)) return 'DEVICE_LOST';
  if (d.state === 'online' && held(d.stateSinceMs, RECOVERY_LADDERS.DEVICE_NOT_READY.afterMs)) return 'DEVICE_NOT_READY';
  if (d.state === 'ready' && held(obs.uiDownSinceMs, RECOVERY_LADDERS.DEVICE_NOT_READY.afterMs)) return 'DEVICE_NOT_READY';
  if (d.state === 'ready' && held(obs.appiumDownSinceMs, RECOVERY_LADDERS.APPIUM_DOWN.afterMs)) return 'APPIUM_DOWN';
  return null;
}

/** Ready, with both UI backends and Appium working: only this ends an episode. */
export function isHealthy(obs: LadderObservation): boolean {
  return obs.device?.state === 'ready' && obs.uiDownSinceMs === null && obs.appiumDownSinceMs === null;
}

/** One evaluation (the 1 s ticker phone.recovery-ladder). The caller runs a `run` decision's rung and reports it with
 *  `afterRung`; it never runs two rungs of one episode without the wait in between. */
export function stepLadder(state: LadderState, obs: LadderObservation): { state: LadderState; decision: LadderDecision } {
  const now = obs.nowMs;
  if (obs.device?.state === 'unauthorized') return { state: { ...state, episode: null }, decision: { kind: 'human', reason: 'UNAUTHORIZED' } };
  const trigger = currentTrigger(obs);
  // A rung that takes the device away must not start the lost-device ladder while it works.
  if (trigger === 'DEVICE_LOST' && now < state.quietUntilMs) {
    return { state, decision: { kind: 'wait', trigger: state.episode?.trigger ?? null, untilMs: state.quietUntilMs } };
  }
  if (trigger === null) {
    if (state.episode === null) return { state, decision: { kind: 'idle' } };
    // Not a trigger yet is not healthy yet: a phone absent for 5 s after a reboot keeps its episode.
    if (!isHealthy(obs)) return { state, decision: { kind: 'wait', trigger: state.episode.trigger, untilMs: state.episode.dueAtMs } };
    return { state: { ...state, episode: null, lastRecovered: { trigger: state.episode.trigger, atMs: now } }, decision: { kind: 'idle' } };
  }
  if (obs.human !== null) return { state, decision: { kind: 'human', reason: obs.human } };
  let episode = state.episode;
  if (episode === null || episode.trigger !== trigger) episode = { trigger, startedAtMs: now, next: 0, dueAtMs: now };
  const ladder = RECOVERY_LADDERS[trigger];
  const next = { ...state, episode };
  const def = ladder.rungs[episode.next];
  if (def === undefined) return { state: next, decision: { kind: 'exhausted', trigger } };
  if (now < episode.dueAtMs) return { state: next, decision: { kind: 'wait', trigger, untilMs: episode.dueAtMs } };
  return { state: next, decision: { kind: 'run', trigger, rung: def.rung } };
}

/** After a `run` decision: 'started' = the rung's job was accepted (wait `waitMs`, keep the device quiet `quietMs`);
 *  'skipped' = the rung is not available here or ran 3 times this hour (go to the next rung at the next tick). */
export function afterRung(state: LadderState, outcome: 'started' | 'skipped', nowMs: number): LadderState {
  const e = state.episode;
  if (e === null) return state;
  const def = RECOVERY_LADDERS[e.trigger].rungs[e.next];
  if (def === undefined) return state;
  if (outcome === 'skipped') return { ...state, episode: { ...e, next: e.next + 1, dueAtMs: nowMs } };
  return {
    ...state,
    episode: { ...e, next: e.next + 1, dueAtMs: nowMs + def.waitMs },
    quietUntilMs: Math.max(state.quietUntilMs, nowMs + def.quietMs),
    lastRung: { rung: def.rung, atMs: nowMs },
  };
}

/** The rung the ladder started that is still taking effect: its quiet window (`quietMs`) is open and its episode has not
 *  ended. Shown as `recovery.activeRung` / `recovery.activeRungAgeMs` on phone.device (C14-4): while it is
 *  USB_POWER_CYCLE or REBOOT_DEVICE the monitor's monitor.device-lost pauses its 30 s count, for at most 180 s (spec
 *  §10.5). A rung without a quiet window takes nothing away and is never active. */
export function activeRung(state: LadderState, nowMs: number): { rung: RecoveryRung; atMs: number } | null {
  const last = state.lastRung;
  if (last === null || state.episode === null) return null;
  const quietMs = Math.max(0, ...Object.values(RECOVERY_LADDERS).flatMap((l) => l.rungs).filter((r) => r.rung === last.rung).map((r) => r.quietMs));
  return nowMs < last.atMs + quietMs ? last : null;
}

/** Facts that make a rung unavailable on this machine (C14-3): the USB rungs need their configuration, the reboot rung
 *  can be switched off (PHONE_RECOVERY_REBOOT, when the phone loses its adb authorisation on a reboot). */
export interface RungFacts { powerCycle: boolean; reauthorize: boolean; reboot: boolean }
export function rungAvailable(rung: RecoveryRung, f: RungFacts): boolean {
  if (rung === 'USB_POWER_CYCLE') return f.powerCycle;
  if (rung === 'USB_REAUTHORIZE') return f.reauthorize;
  if (rung === 'REBOOT_DEVICE') return f.reboot;
  return true;
}
```

- [ ] **Step 4: Run it and see it pass**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/domain/recovery/ladder.spec.ts && pnpm exec tsc -b services/phone`
Expected: `Tests: 11 passed, 11 total`; `tsc -b` prints nothing.

- [ ] **Step 5: Commit**

```bash
cd .. && git add v2/services/phone/src/domain/recovery/ladder.ts v2/services/phone/src/domain/recovery/ladder.spec.ts \
  && git commit -m "feat(v2-phone): decide the next recovery rung as a pure function of what the phone shows" && cd v2
```

### Task 4: The four L3 rungs, the daily reboot cap and `PHONE_RECOVERY_REBOOT`

**Files:**
- Modify (replace the whole file): `v2/services/phone/src/application/use-cases/device-recover.use-case.ts` (plan 11 Task 33: `PLAN11_RUNGS`, `DeviceVitals`, `DeviceRecover`)
- Modify (replace the whole file): `v2/services/phone/src/application/use-cases/recover-device-job.use-case.ts` (plan 11 Task 33: `RecoverDeviceJob`; its `RESTART_APP` line changed by plan 12 Task 26 when that contingency ran — Step 0)
- Modify: `v2/services/phone/src/application/use-cases/device-recover.use-case.spec.ts` (plan 11), `v2/services/phone/src/composition/config.ts` (plan 05), `v2/deploy/env/phone.env.example` (plan 05), `v2/console/src/phone/phone-labels.ts`, `v2/console/src/core/error-text.ts` (plan 11)
- Test: `v2/services/phone/src/application/use-cases/device-recover-l3.spec.ts`; plan 11's `src/application/use-cases/recover-device-job.use-case.spec.ts` and `src/application/device/functional-read.spec.ts` run unchanged

**Interfaces:**
- Consumes: `UsbControl`, `FakeUsbControl` (Task 2); `rungAvailable` (Task 3); from plan 11: `PhoneCore`, `DeviceLease`, `UiBackendManager`, `RiskGatePort`, `HostUnits.restart('jeeta-adb' | 'jeeta-appium')`, `AdbPort.reboot(serial, timeoutMs, guard)`, `JournalRepository.countSince(tenantId, deviceId, step, code, since)`, `PHONE_LIMITS.recoverySameRungPerHour` / `.rebootsPerDay` / `.noRecoveryThermal` / `.noRecoveryBatteryPct`, `flowRig`, `journalRow`, `FakeHostUnits`, `createFlowRegistry`, `AppFlowRegistry.get(accountPackage: PhonePackage): AppFlow | null` (`v2/services/phone/src/application/ports/app-flow-registry.port.ts`); plan 11 Task 33's two files `application/use-cases/device-recover.use-case.ts` (`PLAN11_RUNGS`, `DeviceVitals`, `DeviceRecover`) and `application/use-cases/recover-device-job.use-case.ts` (`RecoverDeviceJob`), which this task replaces; plan 12 Task 26 (only if it ran, `D-IG-PROBE-APP` = `work-profile`): `AppFlowRegistry.get(accountPackage: PhonePackage, role?: AccountRole): AppFlow | null` — the same port file — and the account row's `role`.
- Produces (one class per file, D293): in `v2/services/phone/src/application/use-cases/device-recover.use-case.ts` — `LADDER_ACTOR = { kind: 'system', id: 'phone:recovery-ladder' }`, `interface RungConfig { usb: Pick<UsbControl, 'powerCycleAvailable' | 'reauthorizeAvailable'>; reboot: 'enabled' | 'disabled' }`, `NO_USB`, `interface DeviceVitals` (unchanged), `DeviceRecover` (constructor gains `rungs?: RungConfig`, default nothing configured and reboot enabled); in `v2/services/phone/src/application/use-cases/recover-device-job.use-case.ts` — `REBOOT_TIMEOUT_MS = 15_000`, `RecoverDeviceJob` (constructor gains `usb?: UsbControl`); the refusal reasons of C14-3; `PhoneEnvSchema.PHONE_RECOVERY_REBOOT` (C14-2). Plan 11's `PLAN11_RUNGS` is retired with `LADDER_NOT_BUILT` (C14-3; nothing outside the file imports it).

- [ ] **Step 0: Read the files this task replaces**

Step 3 replaces `device-recover.use-case.ts` and `recover-device-job.use-case.ts` as a whole, so first find every change
made to them after plan 11 Task 33 created them. Run from the repository root:

```bash
git log --format='%h %s' -- v2/services/phone/src/application/use-cases/device-recover.use-case.ts v2/services/phone/src/application/use-cases/recover-device-job.use-case.ts
grep -n 'get(accountPackage' v2/services/phone/src/application/ports/app-flow-registry.port.ts
grep -n 'flows.get(' v2/services/phone/src/application/use-cases/recover-device-job.use-case.ts
```

Expected: the log lists plan 11's `feat(v2-phone): run the L1 recovery rungs under the RECOVERY lease and read the screen
as the K2 check` and, only when plan 12's contingency Task 26 ran, `feat(v2-phone): run the Instagram probe in a work
profile`; the port prints `get(accountPackage: PhonePackage): AppFlow | null;` (plan 11) or
`get(accountPackage: PhonePackage, role?: AccountRole): AppFlow | null;` (plan 12 Task 26); the last command prints the
`RESTART_APP` line with `get(account.packageName)` or `get(account.packageName, account.role)` to match. For every
commit in the log after plan 11's, run `git show <hash> -- v2/services/phone/src/application/use-cases/device-recover.use-case.ts v2/services/phone/src/application/use-cases/recover-device-job.use-case.ts`
and compare it with plan 11 Task 33's text of the two files (`2026-10-02-jeeta-v2-11-phone-messaging-core-part-3.md`).
The one later change the plans make is plan 12 Task 26's role-aware flow lookup in `RESTART_APP` of
`recover-device-job.use-case.ts`, which Step 3 carries over (the paragraph after its code). Any other difference: stop
and merge it by hand into Step 3's files before writing them.

- [ ] **Step 1: Write the failing test**

`v2/services/phone/src/application/use-cases/device-recover-l3.spec.ts`:

```ts
// v2/services/phone/src/application/use-cases/device-recover-l3.spec.ts — the host rungs of the ladder (spec §9.5 L3;
// contracts §6.5(e) "Self-healing" with C14-3): the command (device-recover.use-case.ts) and the job
// (recover-device-job.use-case.ts) together. Synthetic data only (spec §10.6).
import type { AdbCall, AdbPort, AdbResult, LeaseGuard } from '@jeeta/contracts';
import { FakeHostUnits } from '../../../test/fakes/fake-host.fake';
import { FakeUsbControl } from '../../../test/fakes/fake-usb-control.fake';
import { flowRig, type FlowRig } from '../../../test/support/flow-rig';
import { journalRow } from '../../../test/support/rows';
import { createFlowRegistry } from '../../composition/flows';
import { DeviceRecover, LADDER_ACTOR, type DeviceVitals } from './device-recover.use-case';
import { RecoverDeviceJob } from './recover-device-job.use-case';

const OP = { kind: 'operator' as const, id: 'op-1', stepUpAt: 0 };
const READY: DeviceVitals = { state: 'ready', batteryPct: 80, thermal: 'none' };

/** Wraps the simulated phone's adb and records every reboot (the rest is delegated unchanged). `failReboot`: the call
 *  times out the way `adb reboot` does when the phone drops off the bus before the command returns. */
class RecordingAdb implements AdbPort {
  readonly reboots: string[] = [];
  constructor(private readonly inner: AdbPort, private readonly failReboot = false) {}
  serverVersion(t: number): Promise<AdbResult> { return this.inner.serverVersion(t); }
  listDevices(t: number): ReturnType<AdbPort['listDevices']> { return this.inner.listDevices(t); }
  execOut(call: AdbCall & { serial: string }, guard: LeaseGuard | null): Promise<AdbResult> { return this.inner.execOut(call, guard); }
  reconnect(serial: string, t: number): Promise<AdbResult> { return this.inner.reconnect(serial, t); }
  reboot(serial: string, t: number, guard: LeaseGuard): Promise<AdbResult> {
    this.reboots.push(serial);
    if (this.failReboot) return Promise.resolve({ ok: false, code: 'TIMEOUT', message: 'adb reboot timed out', durationMs: t });
    return this.inner.reboot(serial, t, guard);
  }
  forceStop(serial: string, pkg: string, guard: LeaseGuard): Promise<AdbResult> { return this.inner.forceStop(serial, pkg, guard); }
}

function jobRig(rig: FlowRig, usb: FakeUsbControl | undefined, o: { failReboot?: boolean } = {}) {
  const units = new FakeHostUnits();
  const adb = new RecordingAdb(rig.sim.adb, o.failReboot ?? false);
  const job = new RecoverDeviceJob({
    core: rig.core, lease: rig.lease, ui: rig.ui, appium: rig.sim.appium, adb, units, flows: createFlowRegistry([{ accountPackage: 'com.whatsapp.w4b', flow: rig.flow }]),
    device: () => ({ id: rig.device.id, serial: rig.sim.serial, ready: true }), callTimeoutMs: 500, ...(usb === undefined ? {} : { usb }),
  });
  const run = (rung: 'RESTART_ADB_SERVER' | 'USB_REAUTHORIZE' | 'USB_POWER_CYCLE' | 'REBOOT_DEVICE', id = 'j1') =>
    job.execute({ id, payload: { deviceId: rig.device.id, rung, appAccountId: null, reason: 'LADDER_DEVICE_LOST', requestedBy: 'ladder' } });
  return { units, adb, run };
}
const rungRows = (rig: FlowRig): string[][] => rig.w.journal.rows.filter((r) => r.step === 'RECOVERY_RUNG').map((r) => [r.code ?? '', r.status, r.actorId]);

describe('the L3 rungs (spec §9.5; C14-3)', () => {
  it('runs the adb-server restart, the two USB rungs and the reboot, each journaled under the RECOVERY lease', async () => {
    const rig = await flowRig();
    const usb = new FakeUsbControl();
    const j = jobRig(rig, usb);
    for (const [i, rung] of (['RESTART_ADB_SERVER', 'USB_REAUTHORIZE', 'USB_POWER_CYCLE', 'REBOOT_DEVICE'] as const).entries()) {
      expect(await j.run(rung, `j${i}`)).toEqual({ kind: 'done' });
    }
    expect(j.units.restarted).toEqual(['jeeta-adb']);
    expect(usb.calls).toEqual(['reauthorize', 'powerCycle']);
    expect(j.adb.reboots).toEqual([rig.sim.serial]);
    expect(rungRows(rig)).toEqual([
      ['RESTART_ADB_SERVER', 'OK', 'phone:recover:ladder'], ['USB_REAUTHORIZE', 'OK', 'phone:recover:ladder'],
      ['USB_POWER_CYCLE', 'OK', 'phone:recover:ladder'], ['REBOOT_DEVICE', 'OK', 'phone:recover:ladder'],
    ]);
    expect(rig.w.journal.rows.filter((r) => r.step === 'RECOVERY_RUNG').every((r) => r.leaseHolder === 'RECOVERY')).toBe(true);
    expect(rig.w.audit.entries().filter((a) => a.action === 'RECOVERY_RUN')).toHaveLength(4);
  });

  it('a failed rung is journaled FAILED under the rung itself, so it counts toward the limits; the cause is in the audit detail', async () => {
    const rig = await flowRig();
    const usb = new FakeUsbControl();
    usb.failing = true;
    expect(await jobRig(rig, usb).run('USB_POWER_CYCLE')).toEqual({ kind: 'done' });
    expect(rungRows(rig)).toEqual([['USB_POWER_CYCLE', 'FAILED', 'phone:recover:ladder']]);
    expect(rig.w.audit.entries().filter((a) => a.action === 'RECOVERY_RUN').map((a) => a.detail)).toEqual([
      { rung: 'USB_POWER_CYCLE', status: 'FAILED', requestedBy: 'ladder', error: 'COMMON_INTERNAL' },
    ]);
    const none = await flowRig();
    expect(await jobRig(none, undefined).run('USB_REAUTHORIZE')).toEqual({ kind: 'done' });
    expect(rungRows(none)).toEqual([['USB_REAUTHORIZE', 'FAILED', 'phone:recover:ladder']]);
    expect(none.w.audit.entries().filter((a) => a.action === 'RECOVERY_RUN').map((a) => a.detail)).toEqual([
      { rung: 'USB_REAUTHORIZE', status: 'FAILED', requestedBy: 'ladder', error: 'NO_SYSFS_PATH' },
    ]);
  });

  it('a reboot whose adb call fails still counts: after three failed attempts in a day the fourth is refused and skipped', async () => {
    const rig = await flowRig();
    const j = jobRig(rig, new FakeUsbControl(), { failReboot: true });
    for (let i = 0; i < 3; i++) {
      expect(await j.run('REBOOT_DEVICE', `r${i}`)).toEqual({ kind: 'done' });
      await rig.w.clock.advance(2 * 3_600_000);                                     // spread: never 3 in one hour
    }
    expect(j.adb.reboots).toHaveLength(3);
    expect(rungRows(rig).map((r) => [r[0], r[1]])).toEqual([['REBOOT_DEVICE', 'FAILED'], ['REBOOT_DEVICE', 'FAILED'], ['REBOOT_DEVICE', 'FAILED']]);
    expect(await j.run('REBOOT_DEVICE', 'r3')).toEqual({ kind: 'done' });
    expect(j.adb.reboots).toHaveLength(3);                                            // the job re-checked the daily cap
    const cmd = new DeviceRecover({ core: rig.core, riskGate: { accepted: () => true, lastReadAgeMs: () => 0 }, vitals: () => READY, rungs: { usb: new FakeUsbControl(), reboot: 'enabled' } });
    expect(await cmd.execute({ deviceId: rig.device.id, rung: 'REBOOT_DEVICE', appAccountId: null, reason: 'LADDER_DEVICE_NOT_READY' }, { actor: LADDER_ACTOR }))
      .toMatchObject({ ok: false, error: { code: 'PHONE_RECOVERY_RATE_LIMITED', details: { reason: 'REBOOTS_PER_DAY' } } });
  });

  it('a fourth reboot within 24 hours is refused by the command and skipped by the job', async () => {
    const rig = await flowRig();
    const cmd = new DeviceRecover({ core: rig.core, riskGate: { accepted: () => true, lastReadAgeMs: () => 0 }, vitals: () => READY, rungs: { usb: new FakeUsbControl(), reboot: 'enabled' } });
    const req = { deviceId: rig.device.id, rung: 'REBOOT_DEVICE' as const, appAccountId: null, reason: 'LADDER_DEVICE_NOT_READY' };
    for (let i = 0; i < 3; i++) {
      await rig.w.journal.append(null, journalRow(rig.device.id, { step: 'RECOVERY_RUNG', code: 'REBOOT_DEVICE', at: rig.w.clock.wallNow() }));
      await rig.w.clock.advance(2 * 3_600_000);                                     // spread: never 3 in one hour
    }
    expect(await cmd.execute(req, { actor: LADDER_ACTOR })).toMatchObject({ ok: false, error: { code: 'PHONE_RECOVERY_RATE_LIMITED', details: { reason: 'REBOOTS_PER_DAY' } } });
    const j = jobRig(rig, new FakeUsbControl());
    expect(await j.run('REBOOT_DEVICE')).toEqual({ kind: 'done' });
    expect(j.adb.reboots).toEqual([]);
    await rig.w.clock.advance(24 * 3_600_000);
    expect(await cmd.execute(req, { actor: LADDER_ACTOR })).toMatchObject({ ok: true });
  });

  it('refuses the rungs this machine has not configured, and the reboot when it is switched off', async () => {
    const rig = await flowRig();
    const usb = new FakeUsbControl();
    usb.hub = false;
    usb.sysfs = false;
    const cmd = new DeviceRecover({ core: rig.core, riskGate: { accepted: () => true, lastReadAgeMs: () => 0 }, vitals: () => READY, rungs: { usb, reboot: 'disabled' } });
    const req = (rung: 'USB_POWER_CYCLE' | 'USB_REAUTHORIZE' | 'REBOOT_DEVICE' | 'RESTART_ADB_SERVER') => ({ deviceId: rig.device.id, rung, appAccountId: null, reason: 'operator' });
    expect(await cmd.execute(req('USB_POWER_CYCLE'), { actor: OP })).toMatchObject({ ok: false, error: { code: 'PHONE_RECOVERY_UNAVAILABLE', details: { reason: 'NO_USB_HUB' } } });
    expect(await cmd.execute(req('USB_REAUTHORIZE'), { actor: OP })).toMatchObject({ ok: false, error: { code: 'PHONE_RECOVERY_UNAVAILABLE', details: { reason: 'NO_SYSFS_PATH' } } });
    expect(await cmd.execute(req('REBOOT_DEVICE'), { actor: OP })).toMatchObject({ ok: false, error: { code: 'PHONE_RECOVERY_UNAVAILABLE', details: { reason: 'REBOOT_DISABLED' } } });
    expect(await cmd.execute(req('RESTART_ADB_SERVER'), { actor: OP })).toMatchObject({ ok: true });
  });

  it('names who asked: the gateway for an operator, the ladder for its actor, the monitor otherwise', async () => {
    const rig = await flowRig();
    const cmd = new DeviceRecover({ core: rig.core, riskGate: { accepted: () => true, lastReadAgeMs: () => 0 }, vitals: () => READY });
    const req = (rung: 'WAKE_SCREEN' | 'RECONNECT_ADB' | 'RESTART_UI_AUTOMATION') => ({ deviceId: rig.device.id, rung, appAccountId: null, reason: 'test' });
    await cmd.execute(req('WAKE_SCREEN'), { actor: OP });
    await cmd.execute(req('RECONNECT_ADB'), { actor: LADDER_ACTOR });
    await cmd.execute(req('RESTART_UI_AUTOMATION'), { actor: { kind: 'system', id: 'monitor:recovery' } });
    expect(rig.w.jobs.pending('phone.recover').map((j) => [j.payload['rung'], j.payload['requestedBy']])).toEqual([
      ['WAKE_SCREEN', 'gateway'], ['RECONNECT_ADB', 'ladder'], ['RESTART_UI_AUTOMATION', 'monitor'],
    ]);
  });
});
```

In `v2/services/phone/src/application/use-cases/device-recover.use-case.spec.ts` (plan 11), three edits (before → after),
so the plan-11 case speaks of a rung that is still unavailable on a machine without a hub:

1. `  it('refuses the host rungs until plan 14, a human-only state, and a fourth run of a rung within the hour', async () => {` →
   `  it('refuses an unconfigured USB rung, a human-only state, and a fourth run of a rung within the hour', async () => {`
2. `    const req = (rung: 'WAKE_SCREEN' | 'REBOOT_DEVICE' | 'RESTART_APP') => ({ deviceId: rig.device.id, rung, appAccountId: null, reason: 'K2 read failing' });` →
   `    const req = (rung: 'WAKE_SCREEN' | 'USB_POWER_CYCLE' | 'RESTART_APP') => ({ deviceId: rig.device.id, rung, appAccountId: null, reason: 'K2 read failing' });`
3. `    expect(await cmd.execute(req('REBOOT_DEVICE'), { actor: OP })).toMatchObject({ ok: false, error: { code: 'PHONE_RECOVERY_UNAVAILABLE', details: { reason: 'LADDER_NOT_BUILT' } } });` →
   `    expect(await cmd.execute(req('USB_POWER_CYCLE'), { actor: OP })).toMatchObject({ ok: false, error: { code: 'PHONE_RECOVERY_UNAVAILABLE', details: { reason: 'NO_USB_HUB' } } });`

- [ ] **Step 2: Run them and see them fail**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/application/use-cases/device-recover`
Expected: FAIL — `device-recover-l3.spec.ts`: the compile error `Module '"./device-recover.use-case"' has no exported
member 'LADDER_ACTOR'`; `device-recover.use-case.spec.ts`: expected `NO_USB_HUB`, received `LADDER_NOT_BUILT`.

- [ ] **Step 3: Write the rungs and the configuration**

The two files below replace plan 11's two files as a whole, one class each (D293): the command `DeviceRecover` and the
job `RecoverDeviceJob`. Plan 11's `PLAN11_RUNGS` is gone from the command's file: every rung of the table runs (C14-3),
and nothing else imports it.

`v2/services/phone/src/application/use-cases/device-recover.use-case.ts`:

```ts
// v2/services/phone/src/application/use-cases/device-recover.use-case.ts — v2.phone.cmd.device-recover (monitor, gateway,
// the ladder): checks and enqueues the job phone.recover (spec §9.5 L1 and L3; contracts §6.5(c), §6.5(e)
// "Self-healing"; D201, D226; C11-8 as replaced by plan 14's C14-3: every rung runs, the USB rungs only when configured,
// reboots at most 3 a day). The job itself is recover-device-job.use-case.ts (one class per file, D293).
import { domainError, err, ok, type Result } from '@jeeta/kernel';
import { PHONE_LIMITS, type Actor, type AppError, type DeviceState, type RecoveryRung, type RpcRequest, type RpcResponse } from '@jeeta/contracts';
import { thermalAtLeast, type PhoneThermalStatus } from '../../domain/device/thermal';
import { rungAvailable } from '../../domain/recovery/ladder';
import type { PhoneCore } from '../core';
import type { RiskGatePort } from '../ports/risk-gate.port';
import type { UsbControl } from '../ports/usb-control.port';

export interface DeviceVitals { state: DeviceState; batteryPct: number | null; thermal: PhoneThermalStatus | null }
/** The automatic ladder's actor (C14-3): its jobs carry requestedBy 'ladder'. */
export const LADDER_ACTOR = { kind: 'system', id: 'phone:recovery-ladder' } as const satisfies Actor;
/** What the command needs to know about the machine's rungs (C14-3); the defaults are "nothing configured". */
export interface RungConfig { usb: Pick<UsbControl, 'powerCycleAvailable' | 'reauthorizeAvailable'>; reboot: 'enabled' | 'disabled' }
export const NO_USB: Pick<UsbControl, 'powerCycleAvailable' | 'reauthorizeAvailable'> = { powerCycleAvailable: () => false, reauthorizeAvailable: () => false };
const HOUR_MS = 3_600_000;
const DAY_MS = 86_400_000;

const requestedByOf = (actor: Actor): 'gateway' | 'monitor' | 'ladder' =>
  actor.kind === 'operator' ? 'gateway' : actor.kind === 'system' && actor.id === LADDER_ACTOR.id ? 'ladder' : 'monitor';

/** Why a rung cannot run on this machine, or null (C14-3). */
function unavailableReason(rung: RecoveryRung, rungs: RungConfig): 'NO_USB_HUB' | 'NO_SYSFS_PATH' | 'REBOOT_DISABLED' | null {
  const facts = { powerCycle: rungs.usb.powerCycleAvailable(), reauthorize: rungs.usb.reauthorizeAvailable(), reboot: rungs.reboot === 'enabled' };
  if (rungAvailable(rung, facts)) return null;
  return rung === 'USB_POWER_CYCLE' ? 'NO_USB_HUB' : rung === 'USB_REAUTHORIZE' ? 'NO_SYSFS_PATH' : 'REBOOT_DISABLED';
}

export class DeviceRecover {
  private readonly rungs: RungConfig;

  constructor(private readonly d: {
    core: Pick<PhoneCore, 'tenantId' | 'clock' | 'jobs' | 'journal' | 'devices' | 'accounts'>; riskGate: RiskGatePort; vitals: (deviceId: string) => DeviceVitals | null;
    rungs?: RungConfig;
  }) {
    this.rungs = d.rungs ?? { usb: NO_USB, reboot: 'enabled' };
  }

  async execute(req: RpcRequest<'v2.phone.cmd.device-recover'>, ctx: { actor: Actor }): Promise<Result<RpcResponse<'v2.phone.cmd.device-recover'>, AppError>> {
    const c = this.d.core;
    const t = c.tenantId;
    if ((await c.devices.get(t, req.deviceId)) === null) return err(domainError('PHONE_DEVICE_NOT_FOUND', 'no such device'));
    const unavailable = unavailableReason(req.rung, this.rungs);
    if (unavailable !== null) return err(domainError('PHONE_RECOVERY_UNAVAILABLE', `${req.rung} is not available on this machine`, { details: { reason: unavailable } }));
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
      return err(domainError('PHONE_RECOVERY_RATE_LIMITED', `${req.rung} ran 3 times in the last hour`, { details: { reason: 'SAME_RUNG_PER_HOUR' } }));
    }
    if (req.rung === 'REBOOT_DEVICE' && await c.journal.countSince(t, req.deviceId, 'RECOVERY_RUNG', 'REBOOT_DEVICE', new Date(now.getTime() - DAY_MS)) >= PHONE_LIMITS.rebootsPerDay) {
      return err(domainError('PHONE_RECOVERY_RATE_LIMITED', 'the phone was rebooted 3 times in the last 24 hours', { details: { reason: 'REBOOTS_PER_DAY' } }));
    }
    const job = await c.jobs.enqueue(null, {
      tenantId: t, kind: 'phone.recover', runAt: now, dedupKey: `recover:${req.deviceId}:${req.rung}`,
      payload: { deviceId: req.deviceId, rung: req.rung, appAccountId: req.appAccountId, reason: req.reason, requestedBy: requestedByOf(ctx.actor) },
    });
    return ok({ jobId: job.id, deduplicated: job.deduplicated });
  }
}
```

`v2/services/phone/src/application/use-cases/recover-device-job.use-case.ts`:

```ts
// v2/services/phone/src/application/use-cases/recover-device-job.use-case.ts — the job phone.recover: one rung (L1 or L3)
// under the RECOVERY lease, journaled under the rung itself and audited (spec §9.5 L1 and L3; contracts §6.5(e)
// "Self-healing"; D201, D226; C11-8 as replaced by plan 14's C14-3). It re-checks the hourly and the daily limit, because
// the job may run long after the command enqueued it. The command is device-recover.use-case.ts (D293).
import { PHONE_LIMITS, type AdbPort, type RecoveryRung, type UiDriver } from '@jeeta/contracts';
import type { JobResult } from '@jeeta/persistence';
import { audit, type PhoneCore } from '../core';
import type { DeviceLease } from '../lease/device-lease';
import type { ActiveDevice } from '../observations/notification-reader';
import type { AppFlowRegistry } from '../ports/app-flow-registry.port';
import type { HostUnits } from '../ports/host-units.port';
import type { UsbControl } from '../ports/usb-control.port';
import { UIAUTOMATOR2_PACKAGES, type UiBackendManager } from '../ui/ui-backend-manager';

const HOUR_MS = 3_600_000;
const DAY_MS = 86_400_000;
/** How long the job waits for `adb reboot` (the emulator suite of Task 8 waits for the device to leave after it). */
export const REBOOT_TIMEOUT_MS = 15_000;
const ANY_OUTPUT = /[\s\S]*/;

export class RecoverDeviceJob {
  constructor(private readonly d: {
    core: Pick<PhoneCore, 'tenantId' | 'clock' | 'ids' | 'uow' | 'audit' | 'journal' | 'devices' | 'accounts'>; lease: DeviceLease; ui: UiBackendManager;
    appium: Pick<UiDriver, 'endSession'>; adb: AdbPort; units: HostUnits; flows: AppFlowRegistry; device: () => ActiveDevice | null; callTimeoutMs: number;
    usb?: UsbControl;
  }) {}

  async execute(job: { id: string; payload: { deviceId: string; rung: RecoveryRung; appAccountId: string | null; reason: string; requestedBy: string } }): Promise<JobResult> {
    const c = this.d.core;
    const t = c.tenantId;
    const p = job.payload;
    const device = this.d.device();
    if (device === null || device.id !== p.deviceId) return { kind: 'done' };
    const nowMs = c.clock.wallNow().getTime();
    if (await c.journal.countSince(t, p.deviceId, 'RECOVERY_RUNG', p.rung, new Date(nowMs - HOUR_MS)) >= PHONE_LIMITS.recoverySameRungPerHour) return { kind: 'done' };
    if (p.rung === 'REBOOT_DEVICE' && await c.journal.countSince(t, p.deviceId, 'RECOVERY_RUNG', 'REBOOT_DEVICE', new Date(nowMs - DAY_MS)) >= PHONE_LIMITS.rebootsPerDay) return { kind: 'done' };
    const grant = this.d.lease.tryAcquire({ holder: 'RECOVERY', jobId: job.id });
    if (grant === null) return { kind: 'retry', error: 'LEASE_BUSY', delayMs: 2_000 };
    let status: 'OK' | 'FAILED' = 'OK';
    // C14-3: the journal's code is always the rung, so every attempt — failed or not — counts toward the hourly and the
    // daily limit (a reboot whose adb call timed out still took the phone away); the cause goes to the audit detail.
    const code: string = p.rung;
    const failure: { error: string | null } = { error: null };
    const failed = (reason: string): void => { status = 'FAILED'; failure.error = reason.slice(0, 80); };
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
          if (!r.ok) failed(r.error.code);
          break;
        }
        case 'RESTART_ADB_SERVER': {
          // Every adb client of this host talks to this one server: the restart drops the transport, the device tracker
          // reconnects with its own back-off (plan 05 C2), the ladder keeps the device quiet for 30 s (C14-3).
          await this.d.appium.endSession();
          const r = await this.d.units.restart('jeeta-adb');
          if (!r.ok) failed(r.error.code);
          break;
        }
        case 'USB_REAUTHORIZE': {
          const r = this.d.usb === undefined ? null : await this.d.usb.reauthorize();
          if (r === null) failed('NO_SYSFS_PATH'); else if (!r.ok) failed(r.error.code);
          break;
        }
        case 'USB_POWER_CYCLE': {
          const r = this.d.usb === undefined ? null : await this.d.usb.powerCycle();
          if (r === null) failed('NO_USB_HUB'); else if (!r.ok) failed(r.error.code);
          break;
        }
        case 'REBOOT_DEVICE': {
          await this.d.appium.endSession();
          const r = await this.d.adb.reboot(device.serial, REBOOT_TIMEOUT_MS, grant);
          if (!r.ok) failed(r.code);
          break;
        }
      }
    } finally {
      const now = c.clock.wallNow();
      await c.uow.run(async (tx) => {
        await c.journal.append(tx, {
          id: c.ids.next(), tenantId: t, deviceId: p.deviceId, intentId: null, jobId: job.id, leaseHolder: 'RECOVERY', leaseToken: grant.token, seq: 1,
          step: 'RECOVERY_RUNG', status, code, backend: null, durationMs: null, evidenceId: null, actorKind: 'system', actorId: `phone:recover:${p.requestedBy}`, at: now,
        });
        await c.audit.append(tx, audit(c, {
          actor: { kind: 'system', id: 'phone:recover' }, action: 'RECOVERY_RUN', targetKind: 'device', targetId: p.deviceId, correlationId: null,
          detail: { rung: p.rung, status, requestedBy: p.requestedBy, ...(failure.error === null ? {} : { error: failure.error }) },
        }));
      });
      grant.release();
    }
    return { kind: 'done' };
  }
}
```

(Before plan 14, plan 11's `RESTART_APPIUM_SERVER` journaled a failure as `RESTART_APPIUM_SERVER:<code>`, so a failing
restart never counted toward its 3-per-hour limit; the replacement above closes that for every rung.)

**Only when Step 0 found the role-aware port** (`app-flow-registry.port.ts` declares `get(accountPackage: PhonePackage,
role?: AccountRole)`: plan 12 Task 26 ran, and `com.instagram.android` is registered twice, BUSINESS and PROBE): in the
`RESTART_APP` case of `recover-device-job.use-case.ts` above replace

```ts
          const pkg = account === null ? null : (this.d.flows.get(account.packageName)?.packageName ?? account.packageName);
```

with

```ts
          const pkg = account === null ? null : (this.d.flows.get(account.packageName, account.role)?.packageName ?? account.packageName);
```

so a `RESTART_APP` of the work-profile probe account resolves the PROBE flow, not the BUSINESS one. Without plan 12
Task 26 keep the one-argument call: the plan-11 port takes one argument, and `tsc -b` in Step 4 rejects a second one.

`v2/services/phone/src/composition/config.ts` — two edits (before → after):

1. The comment above `PHONE_USB_SYSFS_DEVICE`:
   `  /** sysfs path of the phone's USB device for re-authorisation (rung USB_REAUTHORIZE); set by \`doctor --fix\`. */` →

```ts
  /** sysfs path of the phone's USB device for re-authorisation (rung USB_REAUTHORIZE); set by the operator from
   *  `jeeta-phone usb locate --env` (C14-2: the doctor runs as jeeta-phone and cannot write the root-owned phone.env). */
```

2. After the line `  PHONE_USB_SYSFS_DEVICE: z.string().regex(/^\/sys\/bus\/usb\/devices\/[0-9-.]+$/).optional(),` insert:

```ts
  /** C14-2: 'disabled' when this phone loses its adb authorisation on a reboot (device experiment D-ADB-AUTH-AFTER-REBOOT). */
  PHONE_RECOVERY_REBOOT: z.enum(['enabled', 'disabled']).default('enabled'),
```

`v2/deploy/env/phone.env.example` — replace its last two lines

```dotenv
# PHONE_USB_SYSFS_DEVICE: /sys/bus/usb/devices/<port> of the phone, written by `doctor --fix` (plan 14); unset until then.
#PHONE_USB_SYSFS_DEVICE=
```

with:

```dotenv
# PHONE_USB_SYSFS_DEVICE: /sys/bus/usb/devices/<port> of the phone, from `jeeta-phone usb locate --env` (plan 14, runbook
# phone-recovery.md §2); unset = no USB_REAUTHORIZE rung.
#PHONE_USB_SYSFS_DEVICE=
# PHONE_RECOVERY_REBOOT: `disabled` when this phone loses its adb authorisation on a reboot (device experiment
# D-ADB-AUTH-AFTER-REBOOT, plan 14 Task 22); the ladder then never reboots it.
PHONE_RECOVERY_REBOOT=enabled
```

`v2/console/src/phone/phone-labels.ts` — replace the line `  LADDER_NOT_BUILT: 'bu kurtarma adımı henüz yok (plan 14)',` with:

```ts
  NO_USB_HUB: 'güç anahtarlı USB çoklayıcı ayarlanmamış', NO_SYSFS_PATH: 'telefonun USB yolu ayarlanmamış',
  REBOOT_DISABLED: 'bu telefonda otomatik yeniden başlatma kapalı', REBOOTS_PER_DAY: 'telefon son 24 saatte 3 kez yeniden başlatıldı',
  SAME_RUNG_PER_HOUR: 'bu adım son bir saatte 3 kez çalıştı',
```

`v2/console/src/core/error-text.ts` — two lines (before → after):

1. `  PHONE_RECOVERY_RATE_LIMITED: 'Bu kurtarma adımı son bir saatte 3 kez çalıştı; bir insana bakması gerekiyor.',` →
   `  PHONE_RECOVERY_RATE_LIMITED: 'Bu kurtarma adımı sınırına ulaştı (aynı adım saatte en çok 3 kez, yeniden başlatma günde en çok 3 kez); bir insana bakması gerekiyor.',`
2. `  PHONE_RECOVERY_UNAVAILABLE: 'Bu kurtarma adımı bu makinede yok.',` →
   `  PHONE_RECOVERY_UNAVAILABLE: 'Bu kurtarma adımı bu makinede ayarlanmamış (güç anahtarlı USB çoklayıcı, USB yolu ya da kapalı yeniden başlatma).',`

- [ ] **Step 4: Run them and see them pass**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/application/use-cases/device-recover src/application/use-cases/recover-device-job src/application/device src/composition/config.spec.ts && pnpm exec tsc -b services/phone`
Expected: every suite passes (`device-recover-l3.spec.ts` 6 tests; plan 11's `device-recover.use-case.spec.ts` 1 with
its three edits, `recover-device-job.use-case.spec.ts` 1 and `functional-read.spec.ts` 1 unchanged, with plan 05's
suites under `src/application/device`; plan 05's `config.spec.ts` — its template rule now finds `PHONE_RECOVERY_REBOOT`
in `phone.env.example`); `tsc -b` prints nothing.

Run from `v2/`: `pnpm --filter @jeeta/console typecheck && pnpm --filter @jeeta/console exec vitest run src/phone src/core`
Expected: exit 0.

- [ ] **Step 5: Commit**

```bash
cd .. && git add v2/services/phone/src/application/use-cases/device-recover.use-case.ts v2/services/phone/src/application/use-cases/recover-device-job.use-case.ts \
  v2/services/phone/src/application/use-cases/device-recover.use-case.spec.ts v2/services/phone/src/application/use-cases/device-recover-l3.spec.ts \
  v2/services/phone/src/composition/config.ts v2/deploy/env/phone.env.example \
  v2/console/src/phone/phone-labels.ts v2/console/src/core/error-text.ts \
  && git commit -m "feat(v2-phone): run the adb-server, USB and reboot rungs with a daily reboot cap" && cd v2
```

### Task 5: `RecoveryLadder` — the ladder over time

**Files:**
- Create: `v2/services/phone/src/application/device/recovery-ladder.ts`
- Test: `v2/services/phone/src/application/device/recovery-ladder.spec.ts`

**Interfaces:**
- Consumes: `stepLadder`, `afterRung`, `activeRung`, `INITIAL_LADDER_STATE` and the types of Task 3; `DeviceRecover`, `LADDER_ACTOR` (Task 4, `src/application/use-cases/device-recover.use-case.ts`); `PHONE_LIMITS`, `DeviceState`, `RecoveryRung` from `@jeeta/contracts`; `thermalAtLeast`, `PhoneThermalStatus` (`src/domain/device/thermal.ts`, plan 05); `LogPort` (plan 11); `FakeClock` from `@jeeta/kernel`.
- Produces: `interface LadderDeviceView { deviceId; state; batteryPct; thermal }`, `interface RecoveryLadderDeps { clock; device; uiDown; appiumDown; available; recover: Pick<DeviceRecover, 'execute'>; log }`, `type LadderMetrics`, `class RecoveryLadder { tick(): Promise<void>; metrics(): LadderMetrics }` (the metric names of C14-4, with `recovery.activeRung` and `recovery.activeRungAgeMs` for the monitor's device-lost grace).

- [ ] **Step 1: Write the failing test**

`v2/services/phone/src/application/device/recovery-ladder.spec.ts`:

```ts
// v2/services/phone/src/application/device/recovery-ladder.spec.ts — the 1 s ladder over the fake device (C14-3).
import { domainError, err, FakeClock, ok, type Result } from '@jeeta/kernel';
import type { Actor, AppError, RecoveryRung, RpcRequest, RpcResponse } from '@jeeta/contracts';
import { LADDER_ACTOR } from '../use-cases/device-recover.use-case';
import { RecoveryLadder, type LadderDeviceView } from './recovery-ladder';

class ScriptedRecover {
  readonly asked: Array<{ rung: RecoveryRung; reason: string; actor: Actor }> = [];
  answer: (rung: RecoveryRung) => Result<RpcResponse<'v2.phone.cmd.device-recover'>, AppError> = () => ok({ jobId: '01900000-0000-7000-8000-0000000000f1', deduplicated: false });
  execute(req: RpcRequest<'v2.phone.cmd.device-recover'>, ctx: { actor: Actor }): Promise<Result<RpcResponse<'v2.phone.cmd.device-recover'>, AppError>> {
    this.asked.push({ rung: req.rung, reason: req.reason, actor: ctx.actor });
    return Promise.resolve(this.answer(req.rung));
  }
}
function rig(opts: { available?: (r: RecoveryRung) => boolean } = {}) {
  const clock = new FakeClock('2026-10-02T09:00:00.000Z');
  const recover = new ScriptedRecover();
  const world = { view: { deviceId: 'd1', state: 'ready', batteryPct: 80, thermal: 'none' } as LadderDeviceView | null, uiDown: false, appiumDown: false };
  const ladder = new RecoveryLadder({
    clock, device: () => world.view, uiDown: () => world.uiDown, appiumDown: () => world.appiumDown,
    available: opts.available ?? (() => true), recover, log: { info: () => undefined, warn: () => undefined, error: () => undefined },
  });
  const seconds = async (n: number): Promise<void> => { for (let i = 0; i < n; i++) { await ladder.tick(); await clock.advance(1_000); } };
  return { clock, recover, world, ladder, seconds };
}

describe('RecoveryLadder (spec §9.5 L3)', () => {
  it('a pulled phone: RECONNECT_ADB after 10 s, RESTART_ADB_SERVER 30 s later, both as the ladder; the board sees each step', async () => {
    const t = rig();
    await t.seconds(1);
    t.world.view = { deviceId: 'd1', state: 'absent', batteryPct: null, thermal: null };
    await t.seconds(12);
    expect(t.recover.asked.map((a) => a.rung)).toEqual(['RECONNECT_ADB']);
    expect(t.recover.asked[0]).toMatchObject({ reason: 'LADDER_DEVICE_LOST', actor: LADDER_ACTOR });
    expect(t.ladder.metrics()).toMatchObject({ 'recovery.state': 'waiting', 'recovery.trigger': 'DEVICE_LOST', 'recovery.step': 1, 'recovery.lastRung': 'RECONNECT_ADB' });
    await t.seconds(30);
    expect(t.recover.asked.map((a) => a.rung)).toEqual(['RECONNECT_ADB', 'RESTART_ADB_SERVER']);
  });

  it('the phone back and healthy ends the episode as recovered', async () => {
    const t = rig();
    t.world.view = { deviceId: 'd1', state: 'offline', batteryPct: null, thermal: null };
    await t.seconds(12);
    t.world.view = { deviceId: 'd1', state: 'ready', batteryPct: 80, thermal: 'none' };
    await t.seconds(1);
    expect(t.ladder.metrics()).toMatchObject({ 'recovery.state': 'idle', 'recovery.trigger': null, 'recovery.lastRecovered': 'DEVICE_LOST' });
  });

  it('an unconfigured rung is skipped without asking; a rate-limited one is skipped after asking', async () => {
    const t = rig({ available: (r) => r !== 'USB_REAUTHORIZE' && r !== 'USB_POWER_CYCLE' });
    t.recover.answer = (rung) => (rung === 'RESTART_ADB_SERVER' ? err(domainError('PHONE_RECOVERY_RATE_LIMITED', 'three this hour')) : ok({ jobId: '01900000-0000-7000-8000-0000000000f2', deduplicated: false }));
    t.world.view = { deviceId: 'd1', state: 'absent', batteryPct: null, thermal: null };
    await t.seconds(60);
    expect(t.recover.asked.map((a) => a.rung)).toEqual(['RECONNECT_ADB', 'RESTART_ADB_SERVER']);
    expect(t.ladder.metrics()).toMatchObject({ 'recovery.state': 'exhausted', 'recovery.powerCycleAvailable': false, 'recovery.reauthorizeAvailable': false });
  });

  it('a hot phone or an unauthorized one: no rung is asked for, the board says why', async () => {
    const t = rig();
    t.world.view = { deviceId: 'd1', state: 'online', batteryPct: 80, thermal: 'severe' };
    await t.seconds(90);
    expect(t.recover.asked).toEqual([]);
    expect(t.ladder.metrics()).toMatchObject({ 'recovery.state': 'human', 'recovery.human': 'THERMAL' });
    t.world.view = { deviceId: 'd1', state: 'unauthorized', batteryPct: 80, thermal: 'none' };
    await t.seconds(90);
    expect(t.recover.asked).toEqual([]);
    expect(t.ladder.metrics()).toMatchObject({ 'recovery.human': 'UNAUTHORIZED' });
  });

  it('a UI down for 60 s on a ready phone wakes the screen first; Appium down for 15 s restarts the server', async () => {
    const t = rig();
    t.world.uiDown = true;
    await t.seconds(61);
    expect(t.recover.asked.map((a) => a.rung)).toEqual(['WAKE_SCREEN']);
    const u = rig();
    u.world.appiumDown = true;
    await u.seconds(16);
    expect(u.recover.asked.map((a) => [a.rung, a.reason])).toEqual([['RESTART_APPIUM_SERVER', 'LADDER_APPIUM_DOWN']]);
  });

  it('a power cycle the ladder started is the active rung for its 60 s quiet window, with its age: the device-lost grace of the monitor (spec §10.5)', async () => {
    const t = rig();
    t.world.view = { deviceId: 'd1', state: 'absent', batteryPct: null, thermal: null };
    await t.seconds(101);
    expect(t.recover.asked.map((a) => a.rung)).toEqual(['RECONNECT_ADB', 'RESTART_ADB_SERVER', 'USB_REAUTHORIZE', 'USB_POWER_CYCLE']);
    expect(t.ladder.metrics()).toMatchObject({ 'recovery.activeRung': 'USB_POWER_CYCLE', 'recovery.activeRungAgeMs': 1_000 });
    await t.seconds(60);
    expect(t.ladder.metrics()).toMatchObject({ 'recovery.state': 'exhausted', 'recovery.activeRung': null, 'recovery.activeRungAgeMs': null });
  });

  it('a database error keeps the rung: it is asked again the next second', async () => {
    const t = rig();
    let calls = 0;
    t.recover.answer = () => (++calls === 1 ? err(domainError('COMMON_DB_UNAVAILABLE', 'down', { retriable: true })) : ok({ jobId: '01900000-0000-7000-8000-0000000000f3', deduplicated: false }));
    t.world.view = { deviceId: 'd1', state: 'absent', batteryPct: null, thermal: null };
    await t.seconds(12);
    expect(t.recover.asked.map((a) => a.rung)).toEqual(['RECONNECT_ADB', 'RECONNECT_ADB']);
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/application/device/recovery-ladder.spec.ts`
Expected: FAIL — `Cannot find module './recovery-ladder'`.

- [ ] **Step 3: Write the use case**

`v2/services/phone/src/application/device/recovery-ladder.ts`:

```ts
// v2/services/phone/src/application/device/recovery-ladder.ts — the ticker phone.recovery-ladder (1 s; spec §9.5 L3,
// contracts §6.5(e) "Self-healing" with C14-3). It watches the device, the UI backends and Appium in memory, asks the
// pure ladder what to do, and runs a rung by enqueuing the same phone.recover job an operator or the monitor would
// (v2.phone.cmd.device-recover's use case, actor LADDER_ACTOR), so every limit and the journal are shared.
import { PHONE_LIMITS, type DeviceState, type RecoveryRung } from '@jeeta/contracts';
import type { Clock } from '@jeeta/kernel';
import { thermalAtLeast, type PhoneThermalStatus } from '../../domain/device/thermal';
import {
  activeRung, afterRung, INITIAL_LADDER_STATE, stepLadder, type HumanReason, type LadderDecision, type LadderObservation, type LadderState,
} from '../../domain/recovery/ladder';
import type { LogPort } from '../ports/log.port';
import { LADDER_ACTOR, type DeviceRecover } from '../use-cases/device-recover.use-case';

/** What the ladder reads of the device each second (the DeviceMonitor's snapshot, plan 05). */
export interface LadderDeviceView { deviceId: string; state: DeviceState; batteryPct: number | null; thermal: PhoneThermalStatus | null }
export interface RecoveryLadderDeps {
  clock: Clock;
  device: () => LadderDeviceView | null;
  /** Both UI backends down, or the K2 screen read failing (UiBackendManager.state(), FunctionalRead.metrics()). */
  uiDown: () => boolean;
  /** The phone.appium-server check is down (three failed /status seconds, plan 05). */
  appiumDown: () => boolean;
  available: (rung: RecoveryRung) => boolean;
  recover: Pick<DeviceRecover, 'execute'>;
  log: LogPort;
}
export type LadderMetrics = Record<string, string | number | boolean | null>;

const humanOf = (v: LadderDeviceView): HumanReason | null =>
  thermalAtLeast(v.thermal, PHONE_LIMITS.noRecoveryThermal) ? 'THERMAL'
    : v.batteryPct !== null && v.batteryPct <= PHONE_LIMITS.noRecoveryBatteryPct ? 'BATTERY_LOW' : null;

export class RecoveryLadder {
  private state: LadderState = INITIAL_LADDER_STATE;
  private decision: LadderDecision = { kind: 'idle' };
  private seen: { deviceId: string; state: DeviceState; sinceMs: number } | null = null;
  private uiDownSinceMs: number | null = null;
  private appiumDownSinceMs: number | null = null;

  constructor(private readonly d: RecoveryLadderDeps) {}

  async tick(): Promise<void> {
    const now = this.d.clock.monotonicMs();
    const view = this.d.device();
    if (view === null) this.seen = null;
    else if (this.seen === null || this.seen.deviceId !== view.deviceId || this.seen.state !== view.state) this.seen = { deviceId: view.deviceId, state: view.state, sinceMs: now };
    this.uiDownSinceMs = this.d.uiDown() ? (this.uiDownSinceMs ?? now) : null;
    this.appiumDownSinceMs = this.d.appiumDown() ? (this.appiumDownSinceMs ?? now) : null;
    const obs: LadderObservation = {
      nowMs: now,
      device: this.seen === null ? null : { state: this.seen.state, stateSinceMs: this.seen.sinceMs },
      uiDownSinceMs: this.uiDownSinceMs, appiumDownSinceMs: this.appiumDownSinceMs,
      human: view === null ? null : humanOf(view),
    };
    const r = stepLadder(this.state, obs);
    this.state = r.state;
    this.decision = r.decision;
    if (r.decision.kind !== 'run' || view === null) return;
    const rung = r.decision.rung;
    if (!this.d.available(rung)) { this.state = afterRung(this.state, 'skipped', now); return; }
    const res = await this.d.recover.execute({ deviceId: view.deviceId, rung, appAccountId: null, reason: `LADDER_${r.decision.trigger}` }, { actor: LADDER_ACTOR });
    if (res.ok) {
      this.d.log.info('recovery ladder: rung started', { rung, trigger: r.decision.trigger, jobId: res.value.jobId });
      this.state = afterRung(this.state, 'started', now);
    } else if (res.error.code === 'PHONE_RECOVERY_RATE_LIMITED' || res.error.code === 'PHONE_RECOVERY_UNAVAILABLE') {
      this.d.log.warn('recovery ladder: rung skipped', { rung, code: res.error.code });
      this.state = afterRung(this.state, 'skipped', now);
    } else {
      // PHONE_RECOVERY_NOT_ALLOWED (the next tick sees why), a database error: try the same rung again next second.
      this.d.log.warn('recovery ladder: rung not started', { rung, code: res.error.code });
    }
  }

  /** Metrics of phone.device:<dev> (C14-4). */
  metrics(): LadderMetrics {
    const now = this.d.clock.monotonicMs();
    const d = this.decision;
    const ep = this.state.episode;
    const active = activeRung(this.state, now);
    return {
      'recovery.state': d.kind === 'run' ? 'running' : d.kind === 'wait' ? 'waiting' : d.kind,
      'recovery.trigger': ep?.trigger ?? null,
      'recovery.step': ep === null ? null : ep.next,
      'recovery.human': d.kind === 'human' ? d.reason : null,
      'recovery.lastRung': this.state.lastRung?.rung ?? null,
      'recovery.lastRungAgeMs': this.state.lastRung === null ? null : now - this.state.lastRung.atMs,
      'recovery.lastRecovered': this.state.lastRecovered?.trigger ?? null,
      'recovery.powerCycleAvailable': this.d.available('USB_POWER_CYCLE'),
      'recovery.reauthorizeAvailable': this.d.available('USB_REAUTHORIZE'),
      'recovery.rebootEnabled': this.d.available('REBOOT_DEVICE'),
      // spec §10.5: the monitor pauses monitor.device-lost (≤ 180 s) while this is USB_POWER_CYCLE or REBOOT_DEVICE
      'recovery.activeRung': active?.rung ?? null,
      'recovery.activeRungAgeMs': active === null ? null : now - active.atMs,
    };
  }
}
```

- [ ] **Step 4: Run it and see it pass**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/application/device/recovery-ladder.spec.ts && pnpm exec tsc -b services/phone`
Expected: `Tests: 7 passed, 7 total`; `tsc -b` prints nothing.

- [ ] **Step 5: Commit**

```bash
cd .. && git add v2/services/phone/src/application/device/recovery-ladder.ts v2/services/phone/src/application/device/recovery-ladder.spec.ts \
  && git commit -m "feat(v2-phone): run the recovery ladder through the device-recover command and report its state" && cd v2
```

### Task 6: The ladder in the running service — ticker, adapter and the `phone.device` metrics

**Files:**
- Modify: `v2/services/phone/src/composition/messaging.ts`, `v2/services/phone/src/composition/checks.ts`, `v2/services/phone/src/composition/wiring.ts` (plans 05 and 11)
- Test: `v2/services/phone/test/component/recovery-ladder.component.spec.ts`

**Interfaces:**
- Consumes: `UhubctlSysfsUsbControl`, `UsbControl` (Task 2); `rungAvailable` (Task 3); `DeviceRecover`, `NO_USB` (Task 4, `src/application/use-cases/device-recover.use-case.ts`), `RecoverDeviceJob` (Task 4, `src/application/use-cases/recover-device-job.use-case.ts`); `RecoveryLadder` (Task 5); from plans 05/11: `buildMessaging`, `MessagingDeps`, `Messaging` (with plan 11's `retentionLastOkAgeMs: () => number`), `PeriodicTask` (declared in `src/adapters/inbound/schedule/tickers.ts`, re-exported by `composition/messaging.ts`), `phoneTickers(d): { periodic: PeriodicTask[]; retentionLastOkAgeMs(): number }` (the `tickers` constant of `buildMessaging`), `definePhoneChecks`, `PhoneCheckDeps`, `configurePhoneApp`, `HealthRegistry.stateOf(name)`, `FunctionalRead.metrics().state`, `DeviceMonitor.snapshot()`, `phoneTestApp(opts: { bus: MessageBus; databaseUrl: string; schema?: string }): PhoneTestApp` (plan 05 part 2, `test/support/phone-test-app.ts`), `waitFor`, `FakeDeviceTracker.connect/push`, `JournalRepository.countSince`, `DeviceRepository.list`.
- Produces: `MessagingDeps.usb?: UsbControl`, `MessagingDeps.appiumDown?: () => boolean`, `Messaging.ladder: RecoveryLadder`; the periodic task `phone.recovery-ladder` (1 000 ms, also while the risk gate is closed, C14-6), appended to `Messaging.periodic` after plan 11's `tickers.periodic`; `PhoneCheckDeps.ladder?: () => Metrics | null` merged into `phone.device:<dev>` (C14-4); `PhoneOverrides.usb?: UsbControl` (tests replace the hardware).

- [ ] **Step 1: Write the failing test**

`v2/services/phone/test/component/recovery-ladder.component.spec.ts`:

```ts
// v2/services/phone/test/component/recovery-ladder.component.spec.ts — the ladder wired into the running phone service
// (plan 14 C14-3/C14-4): a pulled cable starts the "absent" ladder after 10 s on the 1 s ticker, its state is on the
// phone.device heartbeat check, the rung reaches the job queue and the journal, and a re-plugged phone ends the episode.
// Real Postgres, in-memory bus, faked device world, no USB hub configured (the USB rungs are skipped, never attempted).
import { join } from 'node:path';
import { RealScheduler, SystemClock } from '@jeeta/kernel';
import type { HeartbeatCheck } from '@jeeta/contracts';
import { InMemoryBus, InMemoryBusNetwork } from '@jeeta/bus';
import { createTestSchema, requireDocker, startPostgres, type PgContainer, type TestSchema } from '@jeeta/test-kit';
import { phoneTestApp, type PhoneTestApp } from '../support/phone-test-app';
import { waitFor } from '../support/wait-for';

const TENANT = '01900000-0000-7000-8000-000000000001';
let pg: PgContainer;
let schema: TestSchema;
let t: PhoneTestApp;
const clock = new SystemClock();
const phoneBus = new InMemoryBus({ service: 'phone', tenantId: TENANT, clock, scheduler: new RealScheduler(), network: new InMemoryBusNetwork() });
const device = (): HeartbeatCheck | undefined => t.app.registry.evaluateAll().find((c) => c.name.startsWith('phone.device:'));

beforeAll(async () => {
  await requireDocker();
  pg = await startPostgres();
  schema = await createTestSchema(pg, { service: 'phone', serviceDir: join(__dirname, '..', '..') });
  t = phoneTestApp({ bus: phoneBus, databaseUrl: schema.runtimeUrl, schema: schema.schema });   // D82: the client is bound to the suite's schema
  await t.app.start();
  t.tracker.connect([{ serial: 'SER-A', state: 'device', model: null }]);
  await waitFor(() => device()?.metrics['device.state'] === 'ready', 'device ready');
}, 120_000);
afterAll(async () => {
  if (t && !t.app.shutdown.shuttingDown) await t.app.shutdown.shutdown('test end', 0);
  await schema?.drop();
  await pg?.stop();
});

describe('the recovery ladder in the phone service (spec §9.5 L3)', () => {
  it('idle on a ready phone, with what this machine can do on the heartbeat', () => {
    expect(device()?.metrics).toMatchObject({ 'recovery.state': 'idle', 'recovery.activeRung': null, 'recovery.powerCycleAvailable': false, 'recovery.reauthorizeAvailable': false, 'recovery.rebootEnabled': true });
  });

  it('a pulled cable: RECONNECT_ADB after 10 s, journaled by the recover job; the re-plugged phone ends the episode', async () => {
    t.tracker.push([]);
    await waitFor(() => device()?.metrics['recovery.state'] === 'waiting' && device()?.metrics['recovery.trigger'] === 'DEVICE_LOST', 'the ladder waits on the absent phone', 5_000);
    await waitFor(() => device()?.metrics['recovery.lastRung'] === 'RECONNECT_ADB', 'first rung after 10 s', 20_000);
    const [row] = await t.app.messaging.core.devices.list(TENANT);
    await waitFor(async () => (await t.app.messaging.core.journal.countSince(TENANT, row?.id ?? '', 'RECOVERY_RUNG', 'RECONNECT_ADB', new Date(0))) === 1, 'the recover job journaled the rung', 20_000);
    t.tracker.push([{ serial: 'SER-A', state: 'device', model: null }]);
    await waitFor(() => device()?.metrics['recovery.state'] === 'idle' && device()?.metrics['recovery.lastRecovered'] !== null, 'episode over', 20_000);
  }, 90_000);
});
```

- [ ] **Step 2: Run it and see it fail**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.contract.config.cjs --runInBand test/component/recovery-ladder.component.spec.ts`
Expected: FAIL — the first case: `expect(received).toMatchObject(expected)` with no `recovery.state` in the device check's
metrics (nothing runs the ladder yet).

- [ ] **Step 3: Wire the ladder**

`v2/services/phone/src/composition/messaging.ts` (plan 11 Task 37) — ten edits (before → after):

1. `import { NOTIFICATION_PACKAGE_FAMILIES, type AdbPort, type NotificationSource, type UiDriver } from '@jeeta/contracts';` →
   `import { NOTIFICATION_PACKAGE_FAMILIES, type AdbPort, type NotificationSource, type RecoveryRung, type UiDriver } from '@jeeta/contracts';`

2. After `import { ManualInputUseCase } from '../application/device/manual-input';` insert:

```ts
import { RecoveryLadder } from '../application/device/recovery-ladder';
```

3. After `import type { SendTapPort } from '../application/ports/send-tap.port';` insert:

```ts
import type { UsbControl } from '../application/ports/usb-control.port';
```

4. Of the two lines that import plan 11's recovery use cases,
   `import { DeviceRecover } from '../application/use-cases/device-recover.use-case';` →
   `import { DeviceRecover, NO_USB } from '../application/use-cases/device-recover.use-case';`
   (the other one, `import { RecoverDeviceJob } from '../application/use-cases/recover-device-job.use-case';`, stays as
   it is).

5. After `import { SyncThread } from '../application/use-cases/sync-thread.use-case';` insert:

```ts
import { rungAvailable } from '../domain/recovery/ladder';
```

6. In `interface MessagingDeps`, after the `overrides?: { appium?: UiDriver; raw?: UiDriver; …` line insert:

```ts
  /** Plan 14 (C14-1, C14-3): the USB rungs (absent = none configured) and the phone.appium-server check's state. */
  usb?: UsbControl;
  appiumDown?: () => boolean;
```

7. In `interface Messaging`, after the line `  watch: AppWatch; functional: FunctionalRead; ingest: IngestObservations; accounts: AccountAdmin; activeDevice: () => ActiveDevice | null;` insert
   (plan 11's `retentionLastOkAgeMs: () => number;` and its comment stay below it):

```ts
  /** Plan 14: the automatic recovery ladder (ticker phone.recovery-ladder) and its phone.device metrics. */
  ladder: RecoveryLadder;
```

8. Before the line `  const handlers = phoneHandlers({ uow: d.uow, tenantId: core.tenantId, useCases: {` insert

```ts
  const recover = new DeviceRecover({ core, riskGate: d.riskGate, vitals, rungs: { usb: d.usb ?? NO_USB, reboot: c.PHONE_RECOVERY_REBOOT } });
```

   and inside that call replace `recover: new DeviceRecover({ core, riskGate: d.riskGate, vitals }),` with `recover,`.

9. Replace the line
   `  const recoverJob = new RecoverDeviceJob({ core, lease, ui, appium, adb: d.adb, units: d.units, flows: d.flows, device: activeDevice, callTimeoutMs: c.PHONE_ADB_CALL_TIMEOUT_MS });` with:

```ts
  const recoverJob = new RecoverDeviceJob({ core, lease, ui, appium, adb: d.adb, units: d.units, flows: d.flows, device: activeDevice, callTimeoutMs: c.PHONE_ADB_CALL_TIMEOUT_MS, ...(d.usb === undefined ? {} : { usb: d.usb }) });
  const available = (rung: RecoveryRung): boolean => rungAvailable(rung, {
    powerCycle: d.usb?.powerCycleAvailable() ?? false, reauthorize: d.usb?.reauthorizeAvailable() ?? false, reboot: c.PHONE_RECOVERY_REBOOT === 'enabled',
  });
  const ladder = new RecoveryLadder({
    clock: d.clock,
    device: () => { const s = d.monitor.snapshot(); return s === null ? null : { deviceId: s.deviceId, state: s.state, batteryPct: s.battery?.pct ?? null, thermal: s.thermalStatus }; },
    // "UI reads failing on both backends" (contracts §6.5(e)): the K2 screen read tries Appium, then raw adb
    uiDown: () => functional.metrics().state === 'down',
    appiumDown: d.appiumDown ?? (() => false), available, recover, log: d.logger,
  });
```

10. Plan 11 declares its tickers in `adapters/inbound/schedule/tickers.ts` (`phoneTickers`, which also owns
    `phone.ledger-retention` and `retentionLastOkAgeMs`); the ladder's ticker is added here, after them, so `tickers.ts`
    and its spec stay as plan 11 wrote them. Replace the line `  const periodic: PeriodicTask[] = tickers.periodic;` with:

```ts
  const periodic: PeriodicTask[] = [
    ...tickers.periodic,
    // plan 14 (C14-3, C14-6): device supervision, also while the risk gate is closed (no rung touches a Meta app); like
    // every periodic task, wiring.ts skips a run while phone.db is not up (a rung is a phone.recover job in that database)
    { name: 'phone.recovery-ladder', intervalMs: 1_000, run: () => ladder.tick() },
  ];
```

    and in the returned object replace `accounts: new AccountAdmin({ core }), activeDevice,` with
    `accounts: new AccountAdmin({ core }), activeDevice, ladder,` (plan 11's
    `retentionLastOkAgeMs: tickers.retentionLastOkAgeMs,` on the next line stays).

`v2/services/phone/src/composition/checks.ts` — three edits:

1. `import type { AdbPort, CheckId } from '@jeeta/contracts';` → `import type { AdbPort, CheckId, Metrics } from '@jeeta/contracts';`
2. In `interface PhoneCheckDeps`, after `  correlationId: () => string;` insert:

```ts
  /** Plan 14 (C14-4): the recovery ladder's metrics, merged into phone.device:<dev>; null before the ladder exists. */
  ladder?: () => Metrics | null;
```

3. In the `phone.device` definition, replace `          return asEvaluation(evaluateDevice({` with `          const e = asEvaluation(evaluateDevice({`,
   and after its closing line `          }), ref);` insert
   `          return { ...e, metrics: { ...e.metrics, ...(deps.ladder?.() ?? {}) } };`.

`v2/services/phone/src/composition/wiring.ts` — five edits:

1. After `import { HostInspectorAdapter } from '../adapters/outbound/host/host-inspector.adapter';` insert:

```ts
import { UhubctlSysfsUsbControl } from '../adapters/outbound/host/usb-control.adapter';
import type { UsbControl } from '../application/ports/usb-control.port';
```

2. In `PhoneOverrides`, after `  units?: HostUnits;` insert:

```ts
  /** Plan 14: the USB rungs (production: uhubctl and sysfs from PHONE_USB_*). */
  usb?: UsbControl;
```

3. Before `  const observer = definePhoneChecks({` insert `  let ladderRef: Messaging['ladder'] | null = null;`, and inside
   that call, after `    correlationId: () => ids.next(),` insert `    ladder: () => ladderRef?.metrics() ?? null,`.
4. In the `buildMessaging({ … })` call, after `    ...(overrides.messaging ? { overrides: overrides.messaging } : {}),` insert:

```ts
    usb: overrides.usb ?? new UhubctlSysfsUsbControl({
      runner, uhubctlBin: config.PHONE_UHUBCTL_BIN, hubLocation: config.PHONE_USB_HUB_LOCATION ?? null, hubPort: config.PHONE_USB_HUB_PORT ?? null,
      sysfsDevice: config.PHONE_USB_SYSFS_DEVICE ?? null,
    }),
    appiumDown: () => registry.stateOf('phone.appium-server') === 'down',
```

5. After the closing `  });` of that call insert `  ladderRef = messaging.ladder;`.

- [ ] **Step 4: Run them and see them pass**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.contract.config.cjs --runInBand test/component/recovery-ladder.component.spec.ts test/component/phone-liveness.component.spec.ts && pnpm --filter @jeeta/phone exec jest --config jest.config.cjs && pnpm exec tsc -b services/phone`
Expected: `recovery-ladder.component.spec.ts` 2 passed; plan 05's liveness component suite unchanged and green; the unit
lane green; `tsc -b` prints nothing.

- [ ] **Step 5: Commit**

```bash
cd .. && git add v2/services/phone/src/composition/messaging.ts v2/services/phone/src/composition/checks.ts v2/services/phone/src/composition/wiring.ts \
  v2/services/phone/test/component/recovery-ladder.component.spec.ts \
  && git commit -m "feat(v2-phone): tick the recovery ladder every second and show it on the device check" && cd v2
```

### Task 7: `jeeta-phone usb locate`, the hub's udev rule and uhubctl on the host

**Files:**
- Create: `v2/services/phone/src/domain/recovery/usb-topology.ts`, `v2/services/phone/src/adapters/outbound/host/sysfs-usb-topology.adapter.ts`, `v2/services/phone/src/adapters/inbound/cli/usb-locate.command.ts`
- Modify: `v2/services/phone/src/composition/cli.ts` (plans 05, 11), `v2/deploy/host/phone/install-phone-host.sh`, `v2/deploy/host/phone/uninstall-phone-host.sh` (plan 05)
- Test: `v2/services/phone/src/domain/recovery/usb-topology.spec.ts`, `v2/services/phone/src/adapters/outbound/host/sysfs-usb-topology.adapter.spec.ts`, `v2/services/phone/src/adapters/inbound/cli/usb-locate.command.spec.ts`, `v2/services/phone/test/deploy/usb-hub.spec.ts`

**Interfaces:**
- Consumes: `AdbCliAdapter.listDevices(timeoutMs)`, `NodeProcessRunner`, `chooseActiveSerial({ configured, known, listed })`, `loadConfig(PhoneEnvSchema)` (plan 05).
- Produces: `interface UsbSysfsEntry { name; serial; idVendor; idProduct }`, `interface PhoneUsbLocation { device; hubLocation; hubPort; hubVendor }`, `locatePhoneUsb(entries, adbSerial)`; `readUsbSysfs(root = '/sys/bus/usb/devices')`; `USB_USAGE`, `type UsbShow`, `parseUsbArgs(args)`, `renderUsbLocation(loc, show)`; the CLI `jeeta-phone usb locate [--env|--udev]` (C14-5); uhubctl ≥ 2.5.0 on the host.

- [ ] **Step 1: Write the failing tests**

`v2/services/phone/src/domain/recovery/usb-topology.spec.ts`:

```ts
// v2/services/phone/src/domain/recovery/usb-topology.spec.ts — synthetic sysfs entries (spec §10.6).
import { locatePhoneUsb, type UsbSysfsEntry } from './usb-topology';

const e = (name: string, serial: string | null, idVendor: string | null = null): UsbSysfsEntry => ({ name, serial, idVendor, idProduct: null });
const BUS: UsbSysfsEntry[] = [e('usb3', null, '1d6b'), e('3-2', null, '2109'), e('3-2.1', 'KEYBOARD-1', '046d'), e('3-2.4', 'TESTSERIAL01', '18d1'), e('3-2.4:1.0', 'TESTSERIAL01')];

describe('locatePhoneUsb', () => {
  it('finds the phone by its adb serial and names its hub and port', () => {
    expect(locatePhoneUsb(BUS, 'TESTSERIAL01')).toEqual({ device: '3-2.4', hubLocation: '3-2', hubPort: 4, hubVendor: '2109' });
  });
  it('a phone on a root port has no hub to switch', () => {
    expect(locatePhoneUsb([e('usb1', null, '1d6b'), e('1-3', 'TESTSERIAL01', '18d1')], 'TESTSERIAL01')).toEqual({ device: '1-3', hubLocation: null, hubPort: null, hubVendor: null });
  });
  it('null when the serial is not on the bus; interfaces never count as devices', () => {
    expect(locatePhoneUsb(BUS, 'OTHER')).toBeNull();
    expect(locatePhoneUsb([e('3-2.4:1.0', 'TESTSERIAL01')], 'TESTSERIAL01')).toBeNull();
  });
});
```

`v2/services/phone/src/adapters/outbound/host/sysfs-usb-topology.adapter.spec.ts`:

```ts
// v2/services/phone/src/adapters/outbound/host/sysfs-usb-topology.adapter.spec.ts — a fake sysfs tree in a temp directory.
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { readUsbSysfs } from './sysfs-usb-topology.adapter';

describe('readUsbSysfs', () => {
  const root = mkdtempSync(join(tmpdir(), 'jeeta-sysfs-'));
  afterAll(() => rmSync(root, { recursive: true, force: true }));
  it('reads serial and ids of every device, skips interfaces, reads a missing attribute as null', async () => {
    const dev = (name: string, files: Record<string, string>): void => {
      mkdirSync(join(root, name));
      for (const [k, v] of Object.entries(files)) writeFileSync(join(root, name, k), `${v}\n`);
    };
    dev('3-2', { idVendor: '2109', idProduct: '2817' });
    dev('3-2.4', { idVendor: '18d1', idProduct: '4ee7', serial: 'TESTSERIAL01' });
    dev('3-2.4:1.0', { serial: 'TESTSERIAL01' });
    expect(await readUsbSysfs(root)).toEqual([
      { name: '3-2', serial: null, idVendor: '2109', idProduct: '2817' },
      { name: '3-2.4', serial: 'TESTSERIAL01', idVendor: '18d1', idProduct: '4ee7' },
    ]);
    expect(await readUsbSysfs(join(root, 'missing'))).toEqual([]);
  });
});
```

`v2/services/phone/src/adapters/inbound/cli/usb-locate.command.spec.ts`:

```ts
// v2/services/phone/src/adapters/inbound/cli/usb-locate.command.spec.ts
import { parseUsbArgs, renderUsbLocation, USB_USAGE } from './usb-locate.command';

describe('jeeta-phone usb locate', () => {
  it('parses locate, --env and --udev; anything else is the usage', () => {
    expect(parseUsbArgs(['locate'])).toEqual({ kind: 'locate', show: 'all' });
    expect(parseUsbArgs(['locate', '--env'])).toEqual({ kind: 'locate', show: 'env' });
    expect(parseUsbArgs(['locate', '--udev'])).toEqual({ kind: 'locate', show: 'udev' });
    for (const bad of [[], ['find'], ['locate', '--all'], ['locate', '--env', 'x']]) expect(parseUsbArgs(bad)).toEqual({ kind: 'usage' });
    expect(USB_USAGE).toBe('usage: jeeta-phone usb locate [--env|--udev]');
  });
  it('prints the phone.env lines and the hub rule for a phone behind a hub', () => {
    const loc = { device: '3-2.4', hubLocation: '3-2', hubPort: 4, hubVendor: '2109' };
    expect(renderUsbLocation(loc, 'env')).toEqual(['PHONE_USB_SYSFS_DEVICE=/sys/bus/usb/devices/3-2.4', 'PHONE_USB_HUB_LOCATION=3-2', 'PHONE_USB_HUB_PORT=4']);
    const udev = renderUsbLocation(loc, 'udev');
    expect(udev.filter((l) => !l.startsWith('#'))).toEqual([
      'SUBSYSTEM=="usb", DRIVER=="usb", ATTR{idVendor}=="2109", GROUP="jeeta-phone", MODE="0660"',
      'SUBSYSTEM=="usb", DRIVER=="hub", ATTRS{idVendor}=="2109", RUN+="/bin/sh -c \'chgrp jeeta-phone $sys$devpath/*-port*/disable; chmod g+w $sys$devpath/*-port*/disable\'"',
    ]);
  });
  it('a phone on a root port gets only the sysfs line and no udev rule (no root hub is ever opened to jeeta-phone)', () => {
    const loc = { device: '1-3', hubLocation: null, hubPort: null, hubVendor: null };
    expect(renderUsbLocation(loc, 'env').filter((l) => !l.startsWith('#'))).toEqual(['PHONE_USB_SYSFS_DEVICE=/sys/bus/usb/devices/1-3']);
    expect(renderUsbLocation(loc, 'udev').filter((l) => !l.startsWith('#'))).toEqual([]);
  });
});
```

`v2/services/phone/test/deploy/usb-hub.spec.ts`:

```ts
// v2/services/phone/test/deploy/usb-hub.spec.ts — the host side of the USB rungs (C14-5): the install brings uhubctl
// ≥ 2.5.0 before the units, the uninstall removes the operator's hub rule, and no script writes that rule itself.
import { readFileSync } from 'node:fs';
import { join } from 'node:path';

const HOST = join(__dirname, '..', '..', '..', '..', 'deploy', 'host', 'phone');
const read = (name: string): string => readFileSync(join(HOST, name), 'utf8');

describe('uhubctl and the hub rule on the host (plan 14)', () => {
  it('install-phone-host.sh installs uhubctl and refuses a version below 2.5.0, before the units are installed', () => {
    const s = read('install-phone-host.sh');
    expect(s).toContain('apt-get install -y -qq --no-install-recommends uhubctl');
    expect(s).toContain('dpkg --compare-versions "${UHUBCTL_VERSION%%-*}" ge 2.5.0');
    expect(s.indexOf('step "uhubctl')).toBeLessThan(s.indexOf('step "units, host rules and CLI'));
  });
  it('uninstall-phone-host.sh removes the 52-jeeta-usb-hub.rules the operator wrote; neither script writes it', () => {
    expect(read('uninstall-phone-host.sh')).toContain('rm -f /etc/udev/rules.d/52-jeeta-usb-hub.rules');
    expect(read('install-phone-host.sh')).not.toContain('52-jeeta-usb-hub.rules');
  });
});
```

- [ ] **Step 2: Run them and see them fail**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/domain/recovery/usb-topology.spec.ts src/adapters/outbound/host/sysfs-usb-topology.adapter.spec.ts src/adapters/inbound/cli/usb-locate.command.spec.ts test/deploy/usb-hub.spec.ts`
Expected: FAIL — `Cannot find module './usb-topology'`, `'./sysfs-usb-topology.adapter'`, `'./usb-locate.command'`;
`usb-hub.spec.ts`: `expect(received).toContain(expected)` (no uhubctl step yet).

- [ ] **Step 3: Write the topology, the adapter, the command and the host steps**

`v2/services/phone/src/domain/recovery/usb-topology.ts`:

```ts
// v2/services/phone/src/domain/recovery/usb-topology.ts — where the phone sits on the USB bus, from the sysfs bus view
// (`/sys/bus/usb/devices/<name>/{serial,idVendor,idProduct}`), for `jeeta-phone usb locate` (C14-5). Pure.

/** One USB device of /sys/bus/usb/devices (interfaces such as "3-2:1.0" are not devices). */
export interface UsbSysfsEntry { name: string; serial: string | null; idVendor: string | null; idProduct: string | null }
/** `hub*` are null when the phone is on a root port: power switching then needs an external hub (spec §12.2). */
export interface PhoneUsbLocation { device: string; hubLocation: string | null; hubPort: number | null; hubVendor: string | null }

const DEVICE_RE = /^([0-9]+)-([0-9]+(?:\.[0-9]+)*)$/;

/** The USB device whose serial is the adb serial (Android reports its USB iSerialNumber as the adb serial), and the hub
 *  port it hangs on: "3-2.4" is port 4 of hub "3-2"; "3-2" is port 2 of the root hub of bus 3. */
export function locatePhoneUsb(entries: readonly UsbSysfsEntry[], adbSerial: string): PhoneUsbLocation | null {
  const phone = entries.find((e) => DEVICE_RE.test(e.name) && e.serial === adbSerial);
  if (phone === undefined) return null;
  const dot = phone.name.lastIndexOf('.');
  if (dot < 0) return { device: phone.name, hubLocation: null, hubPort: null, hubVendor: null };
  const hub = phone.name.slice(0, dot);
  const port = Number(phone.name.slice(dot + 1));
  const vendor = entries.find((e) => e.name === hub)?.idVendor ?? null;
  return { device: phone.name, hubLocation: hub, hubPort: port, hubVendor: vendor !== null && /^[0-9a-f]{4}$/.test(vendor) ? vendor : null };
}
```

`v2/services/phone/src/adapters/outbound/host/sysfs-usb-topology.adapter.ts`:

```ts
// v2/services/phone/src/adapters/outbound/host/sysfs-usb-topology.adapter.ts — reads the USB devices of the sysfs bus view
// (unprivileged; `jeeta-phone usb locate`, C14-5).
import { readdir, readFile } from 'node:fs/promises';
import { join } from 'node:path';
import type { UsbSysfsEntry } from '../../../domain/recovery/usb-topology';

const attr = async (path: string): Promise<string | null> => {
  try {
    const text = (await readFile(path, 'utf8')).trim();
    return text === '' ? null : text;
  } catch {
    return null;
  }
};

export async function readUsbSysfs(root = '/sys/bus/usb/devices'): Promise<UsbSysfsEntry[]> {
  const names = await readdir(root).catch(() => [] as string[]);
  return Promise.all(names.filter((n) => !n.includes(':')).sort().map(async (name) => ({
    name, serial: await attr(join(root, name, 'serial')), idVendor: await attr(join(root, name, 'idVendor')), idProduct: await attr(join(root, name, 'idProduct')),
  })));
}
```

`v2/services/phone/src/adapters/inbound/cli/usb-locate.command.ts`:

```ts
// v2/services/phone/src/adapters/inbound/cli/usb-locate.command.ts — argv and output of `jeeta-phone usb locate` (C14-5):
// the phone.env lines of the two USB rungs and the udev rule that lets jeeta-phone switch the hub's ports. The operator
// copies them as root (runbook phone-recovery.md §2); the CLI runs as jeeta-phone and writes nothing.
import type { PhoneUsbLocation } from '../../../domain/recovery/usb-topology';

export const USB_USAGE = 'usage: jeeta-phone usb locate [--env|--udev]';
export type UsbShow = 'all' | 'env' | 'udev';

export function parseUsbArgs(args: readonly string[]): { kind: 'locate'; show: UsbShow } | { kind: 'usage' } {
  const [sub, flag, extra] = args;
  if (sub !== 'locate' || extra !== undefined) return { kind: 'usage' };
  if (flag === undefined) return { kind: 'locate', show: 'all' };
  if (flag === '--env') return { kind: 'locate', show: 'env' };
  if (flag === '--udev') return { kind: 'locate', show: 'udev' };
  return { kind: 'usage' };
}

export function renderUsbLocation(loc: PhoneUsbLocation, show: UsbShow): string[] {
  const env = [`PHONE_USB_SYSFS_DEVICE=/sys/bus/usb/devices/${loc.device}`];
  if (loc.hubLocation !== null && loc.hubPort !== null) env.push(`PHONE_USB_HUB_LOCATION=${loc.hubLocation}`, `PHONE_USB_HUB_PORT=${String(loc.hubPort)}`);
  else env.push('# the phone is on a root port: USB_POWER_CYCLE needs an external power-switching hub (spec §12.2)');
  const udev = loc.hubVendor === null || loc.hubLocation === null
    ? ['# no hub to switch: no udev rule is needed']
    : [
      '# /etc/udev/rules.d/52-jeeta-usb-hub.rules — from `jeeta-phone usb locate --udev` (runbook phone-recovery.md §2)',
      `# The phone's hub ${loc.hubLocation} (vendor ${loc.hubVendor}): its device node and its ports' disable files, group jeeta-phone (uhubctl).`,
      `SUBSYSTEM=="usb", DRIVER=="usb", ATTR{idVendor}=="${loc.hubVendor}", GROUP="jeeta-phone", MODE="0660"`,
      `SUBSYSTEM=="usb", DRIVER=="hub", ATTRS{idVendor}=="${loc.hubVendor}", RUN+="/bin/sh -c 'chgrp jeeta-phone $sys$devpath/*-port*/disable; chmod g+w $sys$devpath/*-port*/disable'"`,
    ];
  return show === 'env' ? env : show === 'udev' ? udev : [...env, '', ...udev];
}
```

`v2/services/phone/src/composition/cli.ts` — four edits:

1. Append ` | jeeta-phone usb locate [--env|--udev]` at the end of the `USAGE` string, inside its closing quote (plans 11
   and 13 extended it; keep what they wrote). After plan 11 alone it reads
   `const USAGE = 'usage: jeeta-phone doctor [--fix] [--no-ask] | jeeta-phone migrate up|down [--steps N]|status | jeeta-phone account add|remove|list | jeeta-phone usb locate [--env|--udev]';`.
2. After `import { runDoctorCommand } from '../adapters/inbound/cli/doctor.command';` insert:

```ts
import { locatePhoneUsb } from '../domain/recovery/usb-topology';
import { parseUsbArgs, renderUsbLocation, USB_USAGE } from '../adapters/inbound/cli/usb-locate.command';
import { readUsbSysfs } from '../adapters/outbound/host/sysfs-usb-topology.adapter';
```

3. Before `async function main(` add:

```ts
// v2/services/phone/src/composition/cli.ts (addition: the usb sub-command, C14-5)
async function usb(args: readonly string[]): Promise<number> {
  const parsed = parseUsbArgs(args);
  if (parsed.kind === 'usage') { console.log(USB_USAGE); return 64; }
  const config = loadConfig(PhoneEnvSchema);
  const adb = new AdbCliAdapter({ adbBin: config.PHONE_ADB_BIN, serverSocket: config.PHONE_ADB_SERVER_SOCKET, runner: new NodeProcessRunner() });
  const listed = await adb.listDevices(3_000);
  const serial = chooseActiveSerial({ configured: config.PHONE_DEVICE_SERIAL ?? null, known: [], listed: listed.ok ? listed.devices : [] });
  if (!serial) { console.log('no device: plug the phone in and accept "Always allow from this computer", then run usb locate again'); return 2; }
  const loc = locatePhoneUsb(await readUsbSysfs(), serial);
  if (loc === null) { console.log(`the phone (adb serial ${serial}) is not on the USB bus by that serial: is it connected over USB, not Wi-Fi?`); return 2; }
  for (const line of renderUsbLocation(loc, parsed.show)) console.log(line);
  return 0;
}
```

4. In `main`, before the final `  console.log(USAGE);` insert `  if (command === 'usb') return usb(args);`.

`v2/deploy/host/phone/install-phone-host.sh` — before the line `step "units, host rules and CLI (deploy/host/phone/host-files.txt)"` insert:

```bash
step "uhubctl (rung USB_POWER_CYCLE, plan 14)"
if ! dpkg-query -W -f='${Status}' uhubctl 2>/dev/null | grep -q 'install ok installed'; then
  apt-get update -qq && apt-get install -y -qq --no-install-recommends uhubctl >/dev/null
fi
UHUBCTL_VERSION="$(dpkg-query -W -f='${Version}' uhubctl)"
dpkg --compare-versions "${UHUBCTL_VERSION%%-*}" ge 2.5.0 \
  || die "uhubctl $UHUBCTL_VERSION is older than 2.5.0 (Linux 6.0+ switches a port through its sysfs disable file): runbook phone-recovery.md §2"
```

`v2/deploy/host/phone/uninstall-phone-host.sh` — after the line `done < "$V2_DIR/deploy/host/phone/host-files.txt"` insert:

```bash
rm -f /etc/udev/rules.d/52-jeeta-usb-hub.rules   # the operator's hub rule (jeeta-phone usb locate --udev, plan 14)
```

(The uninstall leaves the `uhubctl` package: other software may use it; `apt-get remove uhubctl` is the owner's choice.)

- [ ] **Step 4: Run them and see them pass**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/domain/recovery src/adapters/outbound/host src/adapters/inbound/cli test/deploy && pnpm exec tsc -b services/phone && bash -n deploy/host/phone/install-phone-host.sh && bash -n deploy/host/phone/uninstall-phone-host.sh`
Expected: every suite passes (`usb-topology` 3, `sysfs-usb-topology` 1, `usb-locate.command` 3, `usb-hub` 2, plus plan
05's deploy suites unchanged); `tsc -b` and both `bash -n` print nothing.

- [ ] **Step 5: Commit**

```bash
cd .. && git add v2/services/phone/src/domain/recovery/usb-topology.ts v2/services/phone/src/domain/recovery/usb-topology.spec.ts \
  v2/services/phone/src/adapters/outbound/host/sysfs-usb-topology.adapter.ts v2/services/phone/src/adapters/outbound/host/sysfs-usb-topology.adapter.spec.ts \
  v2/services/phone/src/adapters/inbound/cli/usb-locate.command.ts v2/services/phone/src/adapters/inbound/cli/usb-locate.command.spec.ts \
  v2/services/phone/src/composition/cli.ts v2/services/phone/test/deploy/usb-hub.spec.ts \
  v2/deploy/host/phone/install-phone-host.sh v2/deploy/host/phone/uninstall-phone-host.sh \
  && git commit -m "feat(v2-phone): locate the phone's USB hub port and install uhubctl on the host" && cd v2
```

### Task 8: The device-side rungs on the emulator

**Files:**
- Create: `v2/services/phone/jest.emulator-reboot.config.cjs`, `v2/services/phone/test/emulator-reboot/recovery-rungs.emulator.spec.ts`
- Modify: `v2/services/phone/package.json` (script), `v2/services/phone/test/emulator/run-lane.sh` (plan 11)

**Interfaces:**
- Consumes: `adb`, `exec`, `grant`, `releaseAll`, `SERIAL` from `test/emulator/support/emulator.ts` (plan 11; it needs `PHONE_TEST_ADB_BIN`, `PHONE_TEST_SERIAL`, `PHONE_TEST_ADB_PORT`, `PHONE_TEST_APPIUM_URL`); `AdbPort.reconnect`, `AdbPort.reboot`, `AdbPort.listDevices`; `REBOOT_TIMEOUT_MS` (Task 4, `src/application/use-cases/recover-device-job.use-case.ts`).
- Produces: the script `test:emulator-reboot` (`jest --config jest.emulator-reboot.config.cjs --runInBand`), run by the lane after `test:emulator`.

The unit lane ignores `*.emulator.spec.ts` and plan 11's `jest.emulator.config.cjs` matches only `test/emulator/**`, so
this suite runs only through its own config — last, because it takes the emulator away.

- [ ] **Step 1: Write the failing test**

`v2/services/phone/test/emulator-reboot/recovery-rungs.emulator.spec.ts`:

```ts
// v2/services/phone/test/emulator-reboot/recovery-rungs.emulator.spec.ts — the device-side rungs of the ladder on a real
// Android emulator (spec §9.5 L3, §13.1 layer 3): RECONNECT_ADB drops and re-establishes the transport, REBOOT_DEVICE
// takes the device away and it comes back booted. The USB rungs need real hardware: owner checks X3–X5 of plan 14.
import { REBOOT_TIMEOUT_MS } from '../../src/application/use-cases/recover-device-job.use-case';
import { adb, exec, grant, releaseAll, SERIAL } from '../emulator/support/emulator';

const stateOf = async (): Promise<string> => {
  const r = await adb.listDevices(3_000);
  return r.ok ? (r.devices.find((d) => d.serial === SERIAL)?.state ?? 'absent') : 'adb-server-down';
};
async function until(cond: () => Promise<boolean>, what: string, timeoutMs: number): Promise<number> {
  const start = Date.now();
  while (!(await cond())) {
    if (Date.now() - start > timeoutMs) throw new Error(`timed out after ${timeoutMs} ms waiting for: ${what}`);
    await new Promise((r) => setTimeout(r, 500));
  }
  return Date.now() - start;
}

afterEach(() => releaseAll());

describe('recovery rungs on the emulator (plan 14)', () => {
  it('RECONNECT_ADB: the transport comes back as `device` within 60 s', async () => {
    expect(await adb.reconnect(SERIAL, 10_000)).toMatchObject({ ok: true });
    await until(async () => (await stateOf()) === 'device', 'device after reconnect', 60_000);
  });

  it('REBOOT_DEVICE: the device leaves within 30 s and is back, booted, within 4 minutes', async () => {
    const g = grant('RECOVERY');
    expect(await adb.reboot(SERIAL, REBOOT_TIMEOUT_MS, g)).toMatchObject({ ok: true });
    g.release();
    await until(async () => (await stateOf()) !== 'device', 'the device to leave', 30_000);
    await until(async () => (await stateOf()) === 'device', 'the device to come back', 240_000);
    const g2 = grant('RECOVERY');
    await until(async () => (await exec(['getprop', 'sys.boot_completed'], g2).catch(() => '')).trim() === '1', 'boot completed', 120_000);
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run from `v2/`: `pnpm --filter @jeeta/phone run test:emulator-reboot`
Expected: FAIL — `ERR_PNPM_NO_SCRIPT  Missing script: test:emulator-reboot`.

- [ ] **Step 3: Add the config, the script and the lane step**

`v2/services/phone/jest.emulator-reboot.config.cjs`:

```js
/** v2/services/phone/jest.emulator-reboot.config.cjs — plan 14: the recovery rungs that take the emulator away (adb
 *  reconnect, reboot), run by run-lane.sh after test:emulator so no other suite loses its device. Fails, never skips. */
/** @type {import('jest').Config} */
module.exports = {
  ...require('../../jest.base.cjs'),
  displayName: 'phone:emulator-reboot',
  rootDir: __dirname,
  testMatch: ['<rootDir>/test/emulator-reboot/**/*.emulator.spec.ts'],
  testTimeout: 420_000,
};
```

`v2/services/phone/package.json` — in `"scripts"`, after the `"test:emulator"` entry add
`"test:emulator-reboot": "jest --config jest.emulator-reboot.config.cjs --runInBand",`.

`v2/services/phone/test/emulator/run-lane.sh` — replace the two lines

```bash
PHONE_TEST_ADB_BIN="$PINNED_ADB" PHONE_TEST_SERIAL="$SERIAL" PHONE_TEST_ADB_PORT=5037 PHONE_TEST_APPIUM_URL=http://127.0.0.1:4723 \
  pnpm --filter @jeeta/phone test:emulator || status=$?
```

with:

```bash
PHONE_TEST_ADB_BIN="$PINNED_ADB" PHONE_TEST_SERIAL="$SERIAL" PHONE_TEST_ADB_PORT=5037 PHONE_TEST_APPIUM_URL=http://127.0.0.1:4723 \
  pnpm --filter @jeeta/phone test:emulator || status=$?
# plan 14: the rungs that take the emulator away (reconnect, reboot) run last, after every other emulator suite
if [ "$status" -eq 0 ]; then
  PHONE_TEST_ADB_BIN="$PINNED_ADB" PHONE_TEST_SERIAL="$SERIAL" PHONE_TEST_ADB_PORT=5037 PHONE_TEST_APPIUM_URL=http://127.0.0.1:4723 \
    pnpm --filter @jeeta/phone run test:emulator-reboot || status=$?
fi
```

- [ ] **Step 4: Run it and see it pass**

Run from `v2/`: `pnpm exec tsc -b services/phone && bash -n services/phone/test/emulator/run-lane.sh`
Expected: both print nothing.

On a machine with the Android SDK and an `android-34` emulator booted as `emulator-5554`, with the lane's variables
(`PINNED_ADB`, `FIXTURE_APK`, `ADBKEYBOARD_APK`, `APPIUM_DIR`, `APPIUM_HOME`, `ANDROID_HOME`, as plan 11's lane sets
them), run from `v2/`: `bash services/phone/test/emulator/run-lane.sh`
Expected: plan 11's emulator suites pass, then `phone:emulator-reboot` — `Tests: 2 passed, 2 total`. In CI the
`emulator` job of `.github/workflows/v2-ci.yml` runs the same script on the push of this branch; it must be green before
Task 26.

- [ ] **Step 5: Commit**

```bash
cd .. && git add v2/services/phone/jest.emulator-reboot.config.cjs v2/services/phone/test/emulator-reboot/recovery-rungs.emulator.spec.ts \
  v2/services/phone/package.json v2/services/phone/test/emulator/run-lane.sh \
  && git commit -m "test(v2-phone): prove the reconnect and reboot rungs on the emulator, last in the lane" && cd v2
```
