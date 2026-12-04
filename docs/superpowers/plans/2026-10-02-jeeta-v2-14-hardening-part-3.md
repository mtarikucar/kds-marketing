# Jeeta v2 Hardening (14) Implementation Plan (part 3 of 3)

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Make v2 survive a month alone: the phone's full recovery ladder (adb server restart, USB re-authorisation, USB port power cycle through the switchable hub, device reboot at most 3 a day) running by itself, a key rotation that re-seals every sealed value without ever losing one, a power-loss drill and a clean-machine drill with exact pass criteria and recorded evidence, an alert review that tunes alarms from real incidents without ever relaxing a P1, a 72-hour soak test (with the 8-day adb tail) that passes only on evidence, and the complete runbook set of spec §12.8.

**Architecture:** Three homes, each hexagonal. (1) The phone service (`v2/services/phone`): a pure ladder (`src/domain/recovery/ladder.ts`) decides the next rung from the device state, the UI and Appium health; the application's `RecoveryLadder` runs it on the 1 s ticker `phone.recovery-ladder` through the existing `device-recover` command and `phone.recover` job, which gain the four L3 rungs behind the new `UsbControl` port (adapter: `uhubctl` and the sysfs `authorized` file); its state rides on the `phone.device` heartbeat check. (2) `@jeeta/persistence-pg` gains one shared re-seal routine (`rewrapSealedColumns`, `runRewrapSecrets`) that auth, mail and monitor expose as `node dist/composition/cli.js rewrap-secrets [--check|--verify]`. (3) The host tool `@jeeta/ops` (plan 10) gains `secrets rotate`, `alert-review`, `soak`, `power-drill` and `verify-restore`, each a use case over plan 10's ports (three ports get one method each), plus two systemd units. The drills that need the real machine, phone, hub or power are exact owner procedures in the runbooks, with their pass criteria computed by `jeeta-ops` and their evidence recorded under `docs/v2/drills/`.

**Tech Stack:** TypeScript 6.0.3 (`strict`, `noUncheckedIndexedAccess`, `module: node20`, CommonJS), Node 24.21.0, pnpm 12.8.1 (catalog only), zod 4.6.5, Prisma 7.10.0 + `@prisma/adapter-pg` 7.10.0, pg 8.23.1, PostgreSQL 16.15, NATS 2.15, Jest 30.5.2 + @swc/jest 0.2.39; on the host: Ubuntu Server 24.04 LTS packages `uhubctl` (≥ 2.5.0, checked by the install script) and systemd; the Android emulator lane of plan 11 (`emulator` job, platform android-34). **No new npm package and no new catalog pin.**

**Spec:** `docs/superpowers/specs/2026-10-02-jeeta-v2-architecture-design.md` (sections §9.5 L0–L4 recovery ladder; §12.7 power loss; §12.8 runbooks; §10.2 secrets, key rotation, quarterly clean-machine drill; §12.2 power-switching hub, charge limit; §12.6 restore order; §15.2 "adb yetkisi yeniden başlatmadan ve 8 günden sonra da durur"; §3 B6 dead-man alarm, B7 72-hour soak; §14 M5) and
`docs/v2/contracts.md` (§0 D40, D186, D201, D233, D234, D282, D317; §1.7 error codes; §3.4 `@jeeta/persistence-pg`; §3.6 `@jeeta/crypto` `SecretBox`; §6.1(b) auth "Sealing"; §6.2(b) `mailbox_secrets`, `probe_marker_keys`; §6.5(a) phone env, §6.5(c) `device-recover`, §6.5(e) "Self-healing" and `UsbControl`, §6.5(f) `phone.device`, §6.5(i) host rules; §6.6(b) `alert_channels`, `probe_secrets`, local files, §6.6(g) `GET /snapshot`; §8 audit vocabularies; §9.3 host layout, §9.4 host jobs, §9.6 "Key rotation")

**Depends on:** every earlier plan, merged to `main` before this branch is cut: `2026-10-02-jeeta-v2-01a-foundation-workspace-libs.md`, `2026-10-02-jeeta-v2-01b-foundation-bus-persistence-infra.md` (with `-part-2.md`, `-part-3.md`: `tests/libs-contract`, `pg-subject.ts` `migratedSchema`), `2026-10-02-jeeta-v2-01c-foundation-arch-testkit-ci.md`, `2026-10-02-jeeta-v2-02-auth-service.md` (the sealed columns, `seed-operator.ts` as the CLI pattern), `2026-10-02-jeeta-v2-03-monitor-service.md` (with parts 2, 3: `state.json`, `RestoreStateUseCase`, `GET /snapshot`), `2026-10-02-jeeta-v2-04-gateway-console.md`, `2026-10-02-jeeta-v2-05-phone-liveness-device-experiments.md` (with part 2: `PHONE_USB_*` env, `install-phone-host.sh`, experiment `cap`, `docs/v2/device-experiments.md`), `2026-10-02-jeeta-v2-06-mail-service.md` (with parts 2, 3), `2026-10-02-jeeta-v2-07-conversation-service.md` (`restore-hold`, `global-stop.md`), `2026-10-02-jeeta-v2-08-agent-service.md`, `2026-10-02-jeeta-v2-09-email-end-to-end.md`, `2026-10-02-jeeta-v2-10-operations-baseline.md` (with part 2: `@jeeta/ops`, its ports, `FakeMachine`, `host-files.txt`, the runbooks), `2026-10-02-jeeta-v2-11-phone-messaging-core.md` (with parts 2–4: `DeviceRecover` in `application/use-cases/device-recover.use-case.ts`, `RecoverDeviceJob` in `application/use-cases/recover-device-job.use-case.ts`, `composition/messaging.ts`, `adapters/inbound/schedule/tickers.ts`, `checks.ts`, `wiring.ts`, the emulator lane, `phone-labels.ts`), `2026-10-02-jeeta-v2-12-instagram-dm.md` (with parts 2, 3: Task 1's shared decision reader `v2/tools/experiments-gate/decisions.mjs`, which Task 1 of this plan imports; and, only if its contingency Task 26 ran, the role-aware `AppFlowRegistry.get(accountPackage, role?)`, which Task 4's replacement of `recover-device-job.use-case.ts` keeps) and `2026-10-02-jeeta-v2-13-whatsapp.md` (their probe scenarios run in the soak; no selector, flow or screen of plans 12 and 13 is used here).

This plan is split in three files (PLAN-RULES 18), executed in order on the same branch: **part 1** (`2026-10-02-jeeta-v2-14-hardening.md`) holds the global sections, the Contract additions, the file map and Tasks 1–8 (the phone's recovery ladder); **part 2** (`2026-10-02-jeeta-v2-14-hardening-part-2.md`) Tasks 9–16 (re-sealing, key rotation, the ops ports, the alert review, the soak); **part 3** (this file) Tasks 17–26 (the power-loss drill, the clean-machine drill, the host wiring, the runbook set, the four experiment-gated contingencies, the owner's operations and the verification).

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

## Contract additions and file map

Both are in part 1 (`2026-10-02-jeeta-v2-14-hardening.md`): C14-1 … C14-11 and the full file map. Part 3 starts where
part 2 ended, on the same branch `feat/v2-14-hardening`, with every task of part 2 committed.

---

### Task 17: `jeeta-ops power-drill` — measuring the return after a power cut

**Files:**
- Create: `v2/deploy/ops/src/domain/power-drill.ts`, `v2/deploy/ops/src/application/power-drill.use-case.ts`, `v2/deploy/ops/test/unit/hardening-fixtures.ts`, `v2/docs/runbooks/power-loss-drill.md`
- Test: `v2/deploy/ops/src/application/power-drill.use-case.spec.ts`

**Interfaces:**
- Consumes: `SOAK_SERVICES` (Task 16); `MonitorClient`, `FileSystem`, `PhoneHost.installed`, `HostProbe.file` (plan 10, `CliHostProbe`), `Clock`, `Sleeper`; `MonitorSnapshot` (`services[].green`, `checks[]` with `reporter`, `tier`, `state`, `phone.device:<dev>` `device.state`, `probes[].lastRun`, `incidents[]`); `/proc/stat`'s `btime`; `FakeMachine`, `InstantSleeper`, `snapshot` (plan 10).
- Produces: `POWER_DRILL_RULES = { boundMs: 180_000, watchMs: 900_000, pollMs: 1_000 }`, `PowerDrillArmSchema`, `PowerDrillRecordSchema`, `type PowerDrillRecord`, `notGreen(snap, phoneInstalled)`, `phoneReady(snap)`, `phoneProbeAfter(snap, bootAt)`, `bootTimeOf(procStat)`, `judgePowerDrill(record, powerOnAt)` (`PASS` | `FAIL`, `t0Source` `power-on` | `kernel-start`); `class PowerDrillUseCase { arm(); record(): OpsResult<PowerDrillRecord | 'NOT_ARMED'>; report(powerOnAt) }` (errors `DRILL_UNREADABLE`, `NO_RECORD`, `BAD_ARGUMENT`); the test helpers `checkView(id, state, metrics?)`, `probeView(kind, depth, run)`. The CLI and the boot unit are Task 19.

Spec problem recorded with this plan: the monitor restores each probe slot's last run across restarts (plan 03), so no
phone probe is due right after a boot; "the phone probe answers" within 3 minutes is measured as **phone ready** within
3 minutes plus **one phone probe started after the boot that passed** — the operator starts it from the board as a
measurement, and its own run time (up to the 15-minute turn timeout) is the probe's, not the recovery's.

- [ ] **Step 1: Write the failing test and its fixtures**

`v2/deploy/ops/test/unit/hardening-fixtures.ts`:

```ts
// v2/deploy/ops/test/unit/hardening-fixtures.ts — snapshot parts for plan 14's tests (synthetic, spec §10.6).
import type { MonitorSnapshot } from '@jeeta/contracts';

type CheckView = MonitorSnapshot['checks'][number];
type ProbeView = MonitorSnapshot['probes'][number];
const AT = '2026-10-05T09:00:00.000Z';

export function checkView(id: string, state: 'up' | 'down' | 'unknown', metrics: CheckView['metrics'] = {}): CheckView {
  const reporter = id.slice(0, id.indexOf('.')) as CheckView['reporter'];
  return {
    id, reporter, tier: 'K1', rule: 'condition', severity: 'P2', state, tone: state === 'up' ? 'green' : state === 'down' ? 'red' : 'grey',
    since: AT, observedAt: AT, ageMs: 0, detail: null, metrics, ref: null, badStreak: 0, suppressedBy: null, parentCheckId: null, incidentId: null,
  };
}

/** A configured probe slot whose last run (when given) started at `startedAt` and ended in `state`. */
export function probeView(kind: ProbeView['kind'], depth: ProbeView['depth'], run: { id: string; startedAt: string; state: 'RUNNING' | 'PASSED' | 'FAILED'; trigger?: 'SCHEDULE' | 'OPERATOR' } | null): ProbeView {
  return {
    kind, depth, configured: true, cadenceMs: 1_200_000, pausedReason: null, state: 'up',
    lastRun: run === null ? null : {
      id: run.id, kind, depth, trigger: run.trigger ?? 'OPERATOR', turns: 1, state: run.state, failureClass: null, failureCode: null, failureTurn: null,
      retryOfRunId: null, retryNo: 0, requestedBy: { kind: 'system', id: 'monitor:probe-scheduler' }, startedAt: run.startedAt,
      finishedAt: run.state === 'RUNNING' ? null : run.startedAt, totalMs: null, steps: [],
    },
    lastSuccessAt: null, evidenceAgeMs: 0, evidenceP2AfterMs: 3_600_000, evidenceP1AfterMs: 7_200_000, nextDueAt: null, retryNo: 0,
  };
}
```

`v2/deploy/ops/src/application/power-drill.use-case.spec.ts`:

```ts
// v2/deploy/ops/src/application/power-drill.use-case.spec.ts — Review Focus 4: the drill passes only on what it saw
// after the boot, measured from power-on.
import { FakeClock } from '@jeeta/kernel';
import { snapshot } from '../../test/unit/fixtures';
import { FakeMachine, InstantSleeper, silentLogger } from '../../test/unit/fake-machine';
import { checkView, probeView } from '../../test/unit/hardening-fixtures';
import { judgePowerDrill } from '../domain/power-drill';
import { PowerDrillUseCase } from './power-drill.use-case';

const BOOT = '2026-10-05T09:00:00.000Z';
const RUN = '01900000-0000-7000-8000-0000000000e1';
const DEVICE = 'phone.device:01900000-0000-7000-8000-0000000000d1';

function rig(phoneInstalled = true) {
  const clock = new FakeClock('2026-10-05T09:00:20.000Z');            // the unit starts 20 s after the kernel
  const fm = new FakeMachine(clock);
  fm.phoneInstalled = phoneInstalled;
  const uc = new PowerDrillUseCase({
    files: fm, monitor: fm, phone: fm.asPhone(), clock, sleeper: new InstantSleeper(clock), logger: silentLogger, dir: '/var/lib/jeeta/drills',
    probe: { file: (p) => Promise.resolve(p === '/proc/stat' ? `cpu 1 2 3\nbtime ${Date.parse(BOOT) / 1000}\nprocesses 9\n` : null) },
  });
  return { fm, uc, clock };
}
const ready = (probe: ReturnType<typeof probeView> | null = null) => ({ ...snapshot(), checks: [checkView(DEVICE, 'up', { 'device.state': 'ready' })], probes: probe === null ? [] : [probe] });

describe('jeeta-ops power-drill (spec §12.7; C14-9)', () => {
  it('records from the first snapshot to green, phone ready and a passing phone probe, then disarms', async () => {
    const { fm, uc } = rig();
    expect(await uc.record()).toEqual({ ok: true, value: 'NOT_ARMED' });
    await uc.arm();
    fm.snapshots = [
      ...Array<'DOWN'>(40).fill('DOWN'),                                                              // 09:00:20–09:00:59 nothing answers
      ...Array(30).fill(snapshot({ notGreen: ['mail', 'phone'] })),                                  // 09:01:00–09:01:29
      ...Array(40).fill({ ...snapshot(), checks: [checkView(DEVICE, 'up', { 'device.state': 'online' })] }),   // green at 09:01:30
      ...Array(20).fill(ready()),                                                                    // phone ready at 09:02:10
      ...Array(5).fill(ready(probeView('WHATSAPP', 'full', { id: RUN, startedAt: '2026-10-05T09:02:15.000Z', state: 'RUNNING' }))),
      ready(probeView('WHATSAPP', 'full', { id: RUN, startedAt: '2026-10-05T09:02:15.000Z', state: 'PASSED' })),
    ];
    const r = await uc.record();
    expect(r).toMatchObject({ ok: true, value: {
      bootAt: BOOT, firstSnapshotAt: '2026-10-05T09:01:00.000Z', allGreenAt: '2026-10-05T09:01:30.000Z', phoneReadyAt: '2026-10-05T09:02:10.000Z',
      phoneProbe: { slot: 'WHATSAPP-full', runId: RUN, startedAt: '2026-10-05T09:02:15.000Z' }, notGreenAtEnd: [], openP1AtEnd: [],
    } });
    expect(fm.files.has('/var/lib/jeeta/drills/power-loss.armed')).toBe(false);
    const rep = await uc.report('2026-10-05T11:59:30+03:00');                                       // power-on 30 s before the kernel start
    expect(rep).toMatchObject({ ok: true, value: { verdict: { verdict: 'PASS', t0: '2026-10-05T08:59:30.000Z', t0Source: 'power-on' } } });
  });

  it('a probe that ran before the power loss proves nothing; a slow phone, a slow stack or a stack red at the end fails', async () => {
    const { fm, uc } = rig();
    await uc.arm();
    fm.snapshots = [ready(probeView('WHATSAPP', 'full', { id: RUN, startedAt: '2026-10-05T08:40:00.000Z', state: 'PASSED' }))];
    const r = await uc.record();
    expect(r).toMatchObject({ ok: true, value: { phoneProbe: null, endedAt: '2026-10-05T09:15:20.000Z' } });
    if (!r.ok || r.value === 'NOT_ARMED') throw new Error('record');
    expect(judgePowerDrill(r.value, null).verdict).toBe('FAIL');
    expect(judgePowerDrill({ ...r.value, phoneProbe: { slot: 'WHATSAPP-full', runId: RUN, startedAt: '2026-10-05T09:04:00.000Z', finishedAt: null }, phoneReadyAt: '2026-10-05T09:03:01.000Z' }, null).verdict).toBe('FAIL');
    expect(judgePowerDrill({ ...r.value, phoneProbe: { slot: 'WHATSAPP-full', runId: RUN, startedAt: '2026-10-05T09:04:00.000Z', finishedAt: null } }, null))
      .toMatchObject({ verdict: 'PASS', t0Source: 'kernel-start' });
    expect(judgePowerDrill({ ...r.value, phoneProbe: { slot: 'WHATSAPP-full', runId: RUN, startedAt: '2026-10-05T09:04:00.000Z', finishedAt: null } }, '2026-10-05T08:57:19.000Z').verdict).toBe('FAIL');   // green 181 s after power-on
    // green once within the bound, but a service red again when the recording ended (a crash loop after the boot)
    expect(judgePowerDrill({ ...r.value, phoneProbe: { slot: 'WHATSAPP-full', runId: RUN, startedAt: '2026-10-05T09:04:00.000Z', finishedAt: null }, notGreenAtEnd: ['mail'] }, null).verdict).toBe('FAIL');
  });

  it('without the phone host stack only the services count', async () => {
    const { fm, uc } = rig(false);
    await uc.arm();
    fm.snapshots = [snapshot({ notGreen: ['phone'] })];
    const r = await uc.record();
    expect(r).toMatchObject({ ok: true, value: { phoneInstalled: false, allGreenAt: '2026-10-05T09:00:20.000Z' } });
    if (!r.ok || r.value === 'NOT_ARMED') throw new Error('record');
    expect(judgePowerDrill(r.value, null).verdict).toBe('PASS');
    expect(await uc.report('yesterday')).toMatchObject({ ok: false, error: { code: 'BAD_ARGUMENT' } });
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run from `v2/`: `pnpm --filter @jeeta/ops exec jest --config jest.config.cjs src/application/power-drill.use-case.spec.ts`
Expected: FAIL — `Cannot find module '../domain/power-drill'`.

- [ ] **Step 3: Write the rules, the use case and the runbook**

`v2/deploy/ops/src/domain/power-drill.ts`:

```ts
// v2/deploy/ops/src/domain/power-drill.ts — the power-loss drill of spec §12.7 ("güç geri geldikten sonra 3 dakika
// içinde her servis sağlıklı, telefon probu yanıt verir durumda, insan müdahalesi olmadan"; plan 14, C14-9). Pure:
// what one snapshot says, and the verdict over the recorded moments.
import { z } from 'zod';
import type { MonitorSnapshot } from '@jeeta/contracts';
import { SOAK_SERVICES } from './soak';

/** 3 minutes from power-on (spec §12.7); the boot unit watches 15 minutes at most, one snapshot a second. */
export const POWER_DRILL_RULES = { boundMs: 180_000, watchMs: 900_000, pollMs: 1_000 } as const;
const PHONE_PROBES = ['WHATSAPP', 'INSTAGRAM'];

const Iso = z.iso.datetime();
export const PowerDrillArmSchema = z.object({ v: z.literal(1), armedAt: Iso });
export const PowerDrillRecordSchema = z.object({
  v: z.literal(1), armedAt: Iso, bootAt: Iso, endedAt: Iso, phoneInstalled: z.boolean(),
  firstSnapshotAt: Iso.nullable(), allGreenAt: Iso.nullable(), phoneReadyAt: Iso.nullable(),
  phoneProbe: z.object({ slot: z.string(), runId: z.string(), startedAt: Iso, finishedAt: Iso.nullable() }).nullable(),
  notGreenAtEnd: z.array(z.string()), openP1AtEnd: z.array(z.string()),
});
export type PowerDrillRecord = z.infer<typeof PowerDrillRecordSchema>;

/** Every service green (the phone's own row only when the phone host stack is installed). */
export function notGreen(snap: MonitorSnapshot, phoneInstalled: boolean): string[] {
  return SOAK_SERVICES.filter((s) => (s !== 'phone' || phoneInstalled) && !(snap.services.find((r) => r.service === s)?.green ?? false));
}

/** The phone is ready for a probe: its device check up in state `ready` (DEVICE_STATES, contracts §6.5), and no K1 check
 *  the phone reports down. */
export function phoneReady(snap: MonitorSnapshot): boolean {
  const device = snap.checks.find((c) => c.id.startsWith('phone.device:'));
  if (device?.state !== 'up' || device.metrics['device.state'] !== 'ready') return false;
  return !snap.checks.some((c) => c.reporter === 'phone' && c.tier === 'K1' && c.state === 'down');
}

/** The first phone probe run that started after the boot and passed. */
export function phoneProbeAfter(snap: MonitorSnapshot, bootAt: string): PowerDrillRecord['phoneProbe'] {
  for (const p of snap.probes) {
    const r = p.lastRun;
    if (!PHONE_PROBES.includes(p.kind) || r === null || r.state !== 'PASSED' || Date.parse(r.startedAt) < Date.parse(bootAt)) continue;
    return { slot: `${p.kind}-${p.depth}`, runId: r.id, startedAt: r.startedAt, finishedAt: r.finishedAt };
  }
  return null;
}

/** Kernel start (`btime` of /proc/stat, seconds since the epoch) as an ISO instant. */
export function bootTimeOf(procStat: string): string | null {
  const m = /^btime (\d+)$/m.exec(procStat);
  return m?.[1] === undefined ? null : new Date(Number(m[1]) * 1000).toISOString();
}

export interface PowerDrillVerdict { verdict: 'PASS' | 'FAIL'; t0: string; t0Source: 'power-on' | 'kernel-start'; lines: string[] }

/** T0 is the power-on time the operator noted on a network-synced clock; without it, the kernel start (which leaves
 *  the firmware's seconds out — the report says so). PASS: every service green and, with the phone installed, the phone
 *  ready, each within 3 minutes of T0, a phone probe that started after the boot passed (its own run time is the
 *  probe's, not the recovery's), and every service still green when the recording ended (a stack that turned green for
 *  one second and then fell into a crash loop has not come back). */
export function judgePowerDrill(r: PowerDrillRecord, powerOnAt: string | null): PowerDrillVerdict {
  const t0 = powerOnAt ?? r.bootAt;
  const since = (iso: string | null): number | null => (iso === null ? null : Date.parse(iso) - Date.parse(t0));
  const s = (ms: number | null): string => (ms === null ? 'never' : `${(ms / 1000).toFixed(0)} s`);
  const green = since(r.allGreenAt);
  const ready = since(r.phoneReadyAt);
  const okGreen = green !== null && green <= POWER_DRILL_RULES.boundMs;
  const okPhone = !r.phoneInstalled || (ready !== null && ready <= POWER_DRILL_RULES.boundMs && r.phoneProbe !== null);
  const okEnd = r.notGreenAtEnd.length === 0;
  const lines = [
    `T0 ${t0} (${powerOnAt === null ? 'kernel start: the firmware seconds are not counted' : 'power-on noted by the operator'}); kernel start ${r.bootAt}`,
    `first snapshot ${s(since(r.firstSnapshotAt))}; every service green ${s(green)} (bound 180 s)`,
    r.phoneInstalled ? `phone ready ${s(ready)} (bound 180 s); phone probe ${r.phoneProbe === null ? 'none passed' : `${r.phoneProbe.slot} ${r.phoneProbe.runId} started ${s(since(r.phoneProbe.startedAt))}, passed`}` : 'phone host stack not installed: no phone criterion',
    `at the end: not green [${r.notGreenAtEnd.join(', ')}], open P1 [${r.openP1AtEnd.join(', ')}]`,
  ];
  return { verdict: okGreen && okPhone && okEnd ? 'PASS' : 'FAIL', t0, t0Source: powerOnAt === null ? 'kernel-start' : 'power-on', lines };
}
```

`v2/deploy/ops/src/application/power-drill.use-case.ts`:

```ts
// v2/deploy/ops/src/application/power-drill.use-case.ts — `jeeta-ops power-drill arm|record|report` (spec §12.7; C14-9).
// `arm` leaves a marker; after the power returns, jeeta-power-drill.service (ConditionPathExists=the marker) runs
// `record` once: it watches the monitor's snapshot every second for at most 15 minutes, writes what it saw and removes
// the marker. Nothing here touches the stack: the drill measures, it never helps.
import { err, ok, type Clock, type Sleeper } from '@jeeta/kernel';
import {
  bootTimeOf, judgePowerDrill, notGreen, phoneProbeAfter, phoneReady, POWER_DRILL_RULES, PowerDrillArmSchema, PowerDrillRecordSchema,
  type PowerDrillRecord, type PowerDrillVerdict,
} from '../domain/power-drill';
import { opsError, type FileSystem, type HostProbe, type Logger, type MonitorClient, type OpsResult, type PhoneHost } from './ports';

export interface PowerDrillDeps { files: FileSystem; monitor: MonitorClient; phone: PhoneHost; probe: Pick<HostProbe, 'file'>; clock: Clock; sleeper: Sleeper; logger: Logger; dir: string }
const FILE = { mode: 0o600, uid: 0, gid: 0 } as const;

export class PowerDrillUseCase {
  constructor(private readonly d: PowerDrillDeps) {}
  private get armed(): string { return `${this.d.dir}/power-loss.armed`; }

  async arm(): Promise<string> {
    const { d } = this;
    const at = d.clock.wallNowIso();
    await d.files.ensureDir(d.dir, { mode: 0o700, uid: 0, gid: 0 });
    await d.files.writeAtomic(this.armed, `${JSON.stringify({ v: 1, armedAt: at })}\n`, FILE);
    return at;
  }

  async record(): Promise<OpsResult<PowerDrillRecord | 'NOT_ARMED'>> {
    const { d } = this;
    const text = await d.files.readText(this.armed);
    if (text === null) return ok('NOT_ARMED');
    const arm = PowerDrillArmSchema.safeParse(JSON.parse(text));
    const bootAt = bootTimeOf((await d.probe.file('/proc/stat')) ?? '');
    if (!arm.success || bootAt === null) return err(opsError('DRILL_UNREADABLE', 'the armed marker or /proc/stat is unreadable'));
    const phoneInstalled = await d.phone.installed();
    const r: PowerDrillRecord = {
      v: 1, armedAt: arm.data.armedAt, bootAt, endedAt: bootAt, phoneInstalled, firstSnapshotAt: null, allGreenAt: null, phoneReadyAt: null,
      phoneProbe: null, notGreenAtEnd: [], openP1AtEnd: [],
    };
    const deadline = d.clock.monotonicMs() + POWER_DRILL_RULES.watchMs;
    for (;;) {
      const snap = await d.monitor.snapshot();
      const now = d.clock.wallNowIso();
      if (snap.ok) {
        r.firstSnapshotAt ??= now;
        r.notGreenAtEnd = notGreen(snap.value, phoneInstalled);
        r.openP1AtEnd = snap.value.incidents.filter((i) => i.severity === 'P1' && i.state !== 'RESOLVED').map((i) => i.id);
        if (r.allGreenAt === null && r.notGreenAtEnd.length === 0) r.allGreenAt = now;
        if (phoneInstalled && r.phoneReadyAt === null && phoneReady(snap.value)) r.phoneReadyAt = now;
        if (phoneInstalled && r.phoneProbe === null) r.phoneProbe = phoneProbeAfter(snap.value, bootAt);
      }
      const done = r.allGreenAt !== null && (!phoneInstalled || (r.phoneReadyAt !== null && r.phoneProbe !== null));
      if (done || d.clock.monotonicMs() + POWER_DRILL_RULES.pollMs > deadline) break;
      await d.sleeper.sleep(POWER_DRILL_RULES.pollMs);
    }
    r.endedAt = d.clock.wallNowIso();
    await d.files.writeAtomic(`${d.dir}/power-loss-${bootAt.replace(/[-:]/g, '').slice(0, 15)}.json`, `${JSON.stringify(r)}\n`, FILE);
    await d.files.remove(this.armed);
    d.logger.info('power-loss drill recorded', { allGreenAt: r.allGreenAt, phoneReadyAt: r.phoneReadyAt });
    return ok(r);
  }

  /** The newest record, judged against the operator's power-on time when given. */
  async report(powerOnAt: string | null): Promise<OpsResult<{ record: PowerDrillRecord; verdict: PowerDrillVerdict }>> {
    const { d } = this;
    if (powerOnAt !== null && Number.isNaN(Date.parse(powerOnAt))) return err(opsError('BAD_ARGUMENT', '--power-on-at is an ISO instant (2026-10-05T09:00:00+03:00)'));
    const names = (await d.files.list(d.dir)).filter((n) => /^power-loss-\d{8}T\d{6}\.json$/.test(n)).sort();
    const last = names[names.length - 1];
    if (last === undefined) return err(opsError('NO_RECORD', 'no power-loss drill has been recorded (jeeta-ops power-drill arm, then cut the power)'));
    const parsed = PowerDrillRecordSchema.safeParse(JSON.parse((await d.files.readText(`${d.dir}/${last}`)) ?? 'null'));
    if (!parsed.success) return err(opsError('DRILL_UNREADABLE', `${last} is not a drill record`));
    return ok({ record: parsed.data, verdict: judgePowerDrill(parsed.data, powerOnAt === null ? null : new Date(powerOnAt).toISOString()) });
  }
}
```

`v2/docs/runbooks/power-loss-drill.md`:

````markdown
# Runbook: the power-loss drill (elektrik kesintisi tatbikatı)

Spec §12.7 ("elektrik gelince, insan dokunmadan, 3 dakika içinde her servis sağlıklı ve telefon probu yanıt verir
durumda"), §3 B6 (dead-man alarm within 2 minutes), §12.8; plan 14 C14-9. Owner: the operator, on the real machine,
before go-live and after any change to the machine's power, disk unlock or boot settings. Takes 30 minutes.

## 1. Before you start

- Everything green; a quiet hour (customers may wait 5 minutes).
- A clock synchronised to the network at hand (a phone's clock): you will note the second the power returns.
- BIOS/UEFI "restore on AC power loss" = **Power On** (`machine-setup.md` §1); the disk unlocks with the TPM (§3); the
  phone has no lock screen and its apps start by themselves (`phone-setup.md`).
- The healthchecks.io dead-man checks are configured (Kurulum → alarm kanalları) and you can see their e-mail or app.

## 2. Arm and cut

```bash
sudo jeeta-ops power-drill arm
```

Then pull the plug of the machine **and** of the USB hub at the wall (the router stays on). Note the time. Within
**2 minutes** the dead-man alarm must reach you (spec B6) — note when it arrived.

Wait at least 60 seconds. Plug both back in and note the exact time on the network clock — that is T0. Touch nothing.

## 3. Measure

At boot `jeeta-power-drill.service` watches the monitor's snapshot every second for up to 15 minutes, writes what it saw
under `/var/lib/jeeta/drills/` and disarms itself. As soon as the board shows the phone ready, start one phone probe from
the board (the probe row's run button, `v2.monitor.cmd.run-probe`) — that is a measurement, not a repair; its own run
time is not part of the 3 minutes. Then:

```bash
sudo jeeta-ops power-drill report --power-on-at 2026-10-05T09:00:00+03:00     # T0 as you noted it
```

PASS needs: every service green within 180 s of T0, the phone `ready` (no phone K1 check down) within 180 s, a phone
probe started after the boot that passed, and every service still green when the recording ended (the report's last
line lists any that is not). Without `--power-on-at` the report measures from the kernel start and
says so (the firmware's seconds are then not counted — use it only when T0 was not noted).

## 4. Internet loss (B6, second half)

Unplug the router's uplink (the machine stays on) for 5 minutes. The dead-man alarm must reach you within 2 minutes
(through your phone's mobile data). Plug it back in: the board goes green by itself; the tunnel reconnects.

## 5. Record

`docs/v2/drills/<YYYY-MM-DD>-power-loss.md`: the `power-drill report` output verbatim, the power-cut time, the dead-man
alarm's arrival time (power and internet), and anything you saw on the phone. FAIL → find which step was slow (the
report's lines: first snapshot, every service green, phone ready), fix it, repeat the drill.
````

- [ ] **Step 4: Run it and see it pass**

Run from `v2/`: `pnpm --filter @jeeta/ops exec jest --config jest.config.cjs src/application/power-drill.use-case.spec.ts && pnpm typecheck && pnpm lint`
Expected: `Tests: 3 passed, 3 total`; `pnpm typecheck` and `pnpm lint` exit 0.

- [ ] **Step 5: Commit**

```bash
cd .. && git add v2/deploy/ops/src/domain/power-drill.ts v2/deploy/ops/src/application/power-drill.use-case.ts \
  v2/deploy/ops/src/application/power-drill.use-case.spec.ts v2/deploy/ops/test/unit/hardening-fixtures.ts v2/docs/runbooks/power-loss-drill.md \
  && git commit -m "feat(v2-ops): record and judge the return of every service and the phone after a power cut" && cd v2
```

### Task 18: `jeeta-ops verify-restore` and the clean-machine drill

**Files:**
- Create: `v2/deploy/ops/src/application/verify-restore.use-case.ts`, `v2/docs/runbooks/clean-machine-drill.md`
- Test: `v2/deploy/ops/src/application/verify-restore.use-case.spec.ts`

**Interfaces:**
- Consumes: `notGreen` (Task 17); `REWRAP_COMMAND`, `REWRAP_SERVICES` (Task 14); `ComposeStack.runCapture` (Task 13); `rewrap-secrets --verify` of Tasks 10–12; `MonitorClient`, `PhoneHost.installed`, `ReleaseStore.readState`; `ProbeKind` from `@jeeta/contracts`; `probeView` (Task 17); plan 10's runbooks `machine-setup.md` §1–§6, `backup-and-restore.md` §4–§5, `uninstall-host.sh --purge`, and plan 05's `uninstall-phone-host.sh --purge`.
- Produces: `VERIFY_PROBE_WAIT_MS = 1_800_000`, `interface VerifyRestoreDeps`, `class VerifyRestoreUseCase { execute({ waitProbe }): OpsResult<{ ok; lines }> }`; the owner's procedure of spec §10.2's quarterly drill (a cut-over rehearsal: one live system at a time). The CLI is Task 19.

Spec problem recorded with this plan: a restored copy running **beside** production would watch the same mailbox, the
same tunnel and the same healthchecks, and its AI — once on, as the probe needs — would answer customers production also
answers. The drill is therefore a cut-over: production stops, the clean machine becomes the system, and at the end it
either stays or the system moves back through a fresh backup and a normal restore.

- [ ] **Step 1: Write the failing test**

`v2/deploy/ops/src/application/verify-restore.use-case.spec.ts`:

```ts
// v2/deploy/ops/src/application/verify-restore.use-case.spec.ts
import { FakeClock } from '@jeeta/kernel';
import { d, snapshot } from '../../test/unit/fixtures';
import { FakeMachine, InstantSleeper, silentLogger } from '../../test/unit/fake-machine';
import { probeView } from '../../test/unit/hardening-fixtures';
import { VerifyRestoreUseCase } from './verify-restore.use-case';

const V = 'node dist/composition/cli.js rewrap-secrets --verify';
function rig() {
  const clock = new FakeClock('2026-10-05T09:00:00.000Z');
  const fm = new FakeMachine(clock);
  fm.state = { v: 1, current: { tag: 'jeeta2-0.9.0', bundleDigest: d('b'), installedAt: '2026-10-05T08:00:00.000Z', phoneRelease: null }, previous: null, lastPruneAt: null };
  fm.snapshots = [snapshot({ notGreen: ['phone'] })];
  for (const s of ['auth', 'mail', 'monitor']) fm.captures.set(`${s} ${V}`, [{ code: 0, stdout: `${s === 'auth' ? 'operators.twoFactorSecret' : s === 'mail' ? 'mailbox_secrets.sealed' : 'alert_channels.sealed'} 1/1 opened\n` }]);
  return { fm, uc: new VerifyRestoreUseCase({ compose: fm.asCompose(), monitor: fm, phone: fm.asPhone(), releases: fm.asReleases(), clock, sleeper: new InstantSleeper(clock), logger: silentLogger }) };
}

describe('jeeta-ops verify-restore (spec §10.2 clean-machine drill; C14-9)', () => {
  it('green services and every sealed value opening; the probe must start after the check began', async () => {
    const { fm, uc } = rig();
    expect(await uc.execute({ waitProbe: null })).toEqual({ ok: true, value: { ok: true, lines: [
      'services: every service green', 'ai mode: ON (RESTORE_HOLD until the operator turns the AI back on, spec §12.6)',
      'auth: operators.twoFactorSecret 1/1 opened', 'mail: mailbox_secrets.sealed 1/1 opened', 'monitor: alert_channels.sealed 1/1 opened',
    ] } });
    fm.snapshots = [snapshot({ notGreen: ['phone'] }), { ...snapshot(), probes: [probeView('EMAIL', 'full', { id: '01900000-0000-7000-8000-0000000000e2', startedAt: '2026-10-05T08:00:00.000Z', state: 'PASSED' })] },
      { ...snapshot(), probes: [probeView('EMAIL', 'full', { id: '01900000-0000-7000-8000-0000000000e3', startedAt: '2026-10-05T09:12:00.000Z', state: 'PASSED' })] }];
    const r = await uc.execute({ waitProbe: 'EMAIL' });
    expect(r.ok && r.value.lines.slice(-1)).toEqual(['probe: EMAIL-full 01900000-0000-7000-8000-0000000000e3 passed']);
  });
  it('a sealed value that does not open fails the drill, and so does a probe that never passes', async () => {
    const { fm, uc } = rig();
    fm.captures.set(`mail ${V}`, [{ code: 1, stdout: 'mailbox_secrets.sealed 0/1 opened unopenable 1\n' }]);
    const r = await uc.execute({ waitProbe: 'WHATSAPP' });
    expect(r).toMatchObject({ ok: true, value: { ok: false } });
    expect(r.ok && r.value.lines.filter((l) => l.startsWith('mail') || l.startsWith('probe'))).toEqual([
      'mail: mailbox_secrets.sealed 0/1 opened unopenable 1', 'mail: rewrap-secrets --verify exited 1: a sealed value does not open',
      'probe: no WHATSAPP probe passed within 30 minutes of 2026-10-05T09:00:00.000Z',
    ]);
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run from `v2/`: `pnpm --filter @jeeta/ops exec jest --config jest.config.cjs src/application/verify-restore.use-case.spec.ts`
Expected: FAIL — `Cannot find module './verify-restore.use-case'`.

- [ ] **Step 3: Write the use case and the runbook**

`v2/deploy/ops/src/application/verify-restore.use-case.ts`:

```ts
// v2/deploy/ops/src/application/verify-restore.use-case.ts — `jeeta-ops verify-restore [--wait-probe EMAIL|WHATSAPP|INSTAGRAM]`:
// the machine's half of the clean-machine drill (spec §10.2 "çeyreklik temiz makine tatbikatı … giriş, mühür açma ve prob
// kanıtlanır"; C14-9): every service green, every sealed value of auth, mail and monitor opens under the restored rings
// (`rewrap-secrets --verify`), and — when asked — a probe of that kind passes after the check began. The login is the
// operator's own proof in the browser (runbook clean-machine-drill.md §4).
import { err, ok, type Clock, type Sleeper } from '@jeeta/kernel';
import type { ProbeKind } from '@jeeta/contracts';
import { notGreen } from '../domain/power-drill';
import { REWRAP_COMMAND, REWRAP_SERVICES } from './rotate-key.use-case';
import { opsError, type ComposeStack, type Logger, type MonitorClient, type OpsResult, type PhoneHost, type ReleaseStore } from './ports';

export const VERIFY_PROBE_WAIT_MS = 1_800_000;
const POLL_MS = 5_000;

export interface VerifyRestoreDeps { compose: ComposeStack; monitor: MonitorClient; phone: PhoneHost; releases: ReleaseStore; clock: Clock; sleeper: Sleeper; logger: Logger }

export class VerifyRestoreUseCase {
  constructor(private readonly d: VerifyRestoreDeps) {}

  async execute(o: { waitProbe: ProbeKind | null }): Promise<OpsResult<{ ok: boolean; lines: string[] }>> {
    const { d } = this;
    const tag = (await d.releases.readState()).current?.tag ?? null;
    if (tag === null) return err(opsError('NOT_INSTALLED', 'no release is installed'));
    const began = d.clock.wallNowIso();
    const lines: string[] = [];
    let good = true;
    const snap = await d.monitor.snapshot();
    if (!snap.ok) return snap;
    const red = notGreen(snap.value, await d.phone.installed());
    lines.push(red.length === 0 ? 'services: every service green' : `services: NOT green [${red.join(', ')}]`);
    lines.push(`ai mode: ${String(snap.value.control.aiMode)} (RESTORE_HOLD until the operator turns the AI back on, spec §12.6)`);
    good &&= red.length === 0;
    for (const service of REWRAP_SERVICES) {
      const r = await d.compose.runCapture(tag, service, [...REWRAP_COMMAND, '--verify']);
      if (!r.ok) return r;
      const out = r.value.stdout.split('\n').map((l) => l.trim()).filter((l) => l !== '');
      lines.push(...out.map((l) => `${service}: ${l}`));
      if (r.value.code !== 0) { good = false; lines.push(`${service}: rewrap-secrets --verify exited ${r.value.code}: a sealed value does not open`); }
    }
    if (o.waitProbe !== null) {
      const deadline = d.clock.monotonicMs() + VERIFY_PROBE_WAIT_MS;
      let passed: string | null = null;
      for (;;) {
        const s = await d.monitor.snapshot();
        const run = s.ok ? s.value.probes.find((p) => p.kind === o.waitProbe && p.lastRun?.state === 'PASSED' && Date.parse(p.lastRun.startedAt) >= Date.parse(began))?.lastRun ?? null : null;
        if (run !== null) { passed = `${run.kind}-${run.depth} ${run.id}`; break; }
        if (d.clock.monotonicMs() + POLL_MS > deadline) break;
        await d.sleeper.sleep(POLL_MS);
      }
      lines.push(passed === null ? `probe: no ${o.waitProbe} probe passed within 30 minutes of ${began}` : `probe: ${passed} passed`);
      good &&= passed !== null;
    }
    return ok({ ok: good, lines });
  }
}
```

`v2/docs/runbooks/clean-machine-drill.md`:

````markdown
# Runbook: the quarterly clean-machine drill (temiz makine tatbikatı)

Spec §10.2 ("Çeyreklik temiz makine tatbikatı: dış depo ve çevrimdışı anahtarla yeni bir makinede kurulum; giriş, mühür
açma ve prob kanıtlanır"), §12.6; plan 14 C14-9. Owner: the operator. Once a quarter; 2–3 hours during which customers
are answered late (announce a quiet hour; nothing is lost: mail stays in the mailbox, the phone keeps its chats).

This is a **cut-over rehearsal**: a second, freshly installed machine is built only from the off-site repository and the
offline age key, and becomes the system for the drill. There is only ever one live system — two copies watching the
same mailbox, tunnel and phone would answer customers twice — so production is stopped first. At the end either the
drill machine stays (the old one is wiped and becomes the spare), or the system moves back with a fresh backup.

## 1. What you need

- A second machine that meets `machine-setup.md` §0 (it may be the spare from the last drill), wiped.
- From the password manager / your safe: the restic password, the S3 keys, the **offline age key** (`jeeta-backup.key`).
  Nothing is copied from the production machine.
- The USB hub with the phone (it moves to the drill machine with its cable).

## 2. Build the drill machine from nothing

1. `machine-setup.md` §1–§6 on the drill machine, with the tag production runs (`sudo jeeta-ops status` on production
   shows it). Install the phone host stack too (`phone-setup.md`, the host part only; do not pair the phone).
2. On production: `sudo jeeta-ops backup physical && sudo jeeta-ops backup logical && sudo jeeta-ops backup offsite`
   (the newest data and secret package off-site), then stop it: `jc stop` and `sudo systemctl stop jeeta-phone`.
   From here on production is down.
3. Move the hub's USB cable from production to the drill machine.
4. On the drill machine: `backup-and-restore.md` §5 steps 2–4 — the secret package from the off-site repository,
   decrypted with the offline key, unpacked; `sudo jeeta-ops secrets check` → `secrets OK`;
   `sudo /opt/jeeta/bin/update.sh <tag> --first-install`; then `sudo jeeta-ops restore --snapshot latest --confirm <tag>`.
   The AI is on `RESTORE_HOLD` before any service starts (spec §12.6).

## 3. Prove it (record every output)

1. **Unseal and health:**
   ```bash
   sudo jeeta-ops verify-restore
   ```
   Every service green; every `rewrap-secrets --verify` line `<n>/<n> opened` for auth, mail and monitor;
   `verify-restore: OK`.
2. **Login:** from your own computer, open the console's public address. Cloudflare Access, then e-mail + password,
   then the TOTP code from your authenticator: you are in. (This opens the TOTP secret sealed by the old machine.)
3. **The phone:** the board shows the phone `ready` — the adb key came back with the secret package, so the phone did
   not ask "Allow USB debugging?" again. If it asked: the package lacked `/var/lib/jeeta-phone/home/.android`; record it.
4. **Probe:** Konuşmalar → "insan bekliyor": answer or dismiss what arrived; turn the AI on with step-up (Kurulum → **AI
   kipi** → **AI’ı aç** → **Evet, AI’ı aç**). Then:
   ```bash
   sudo jeeta-ops verify-restore --wait-probe EMAIL
   ```
   and start an e-mail probe from the board (the probe row's run button). The last line: `probe: EMAIL-<depth> <run id> passed`.
   With the phone channels in use, run the same with `--wait-probe WHATSAPP` / `INSTAGRAM`.

## 4. End the drill

- **Keep the drill machine (preferred):** it is now production. On the old machine: `jc down`,
  `sudo /opt/jeeta/current/deploy/host/uninstall-host.sh --purge`, `sudo deploy/host/phone/uninstall-phone-host.sh --purge`
  (from its v2 checkout), remove the docker volumes, then wipe the disk (it held the keys). It is the next spare.
- **Move back:** on the drill machine `sudo jeeta-ops backup physical && sudo jeeta-ops backup logical && sudo jeeta-ops backup offsite`,
  then `jc stop` and `sudo systemctl stop jeeta-phone`; move the hub's cable back; on the original machine
  `sudo jeeta-ops restore --snapshot latest --confirm <tag>` (`backup-and-restore.md` §4) and turn the AI on again after
  the review. Then wipe the drill machine as in the first bullet.
- Either way, if real keys now exist on a machine that will be wiped or lent, rotate them afterwards
  (`secret-key-rotation.md`).

## 5. Record

`docs/v2/drills/<YYYY-MM-DD>-clean-machine.md`: the tag, the snapshot id, the times (production stopped, restore done,
login, probe passed), the `verify-restore` outputs verbatim, the phone line, and which end you chose. A failed step is
fixed in the runbook or the tooling the same week and the drill repeated.
````

- [ ] **Step 4: Run it and see it pass**

Run from `v2/`: `pnpm --filter @jeeta/ops exec jest --config jest.config.cjs src/application/verify-restore.use-case.spec.ts && pnpm typecheck && pnpm lint`
Expected: `Tests: 2 passed, 2 total`; `pnpm typecheck` and `pnpm lint` exit 0.

- [ ] **Step 5: Commit**

```bash
cd .. && git add v2/deploy/ops/src/application/verify-restore.use-case.ts v2/deploy/ops/src/application/verify-restore.use-case.spec.ts \
  v2/docs/runbooks/clean-machine-drill.md \
  && git commit -m "feat(v2-ops): prove a restored machine unseals every value and passes a probe" && cd v2
```

### Task 19: The commands, the two units and their install

**Files:**
- Create: `v2/deploy/systemd/jeeta-soak-sample.service`, `v2/deploy/systemd/jeeta-soak-sample.timer`, `v2/deploy/systemd/jeeta-power-drill.service`
- Modify: `v2/deploy/ops/src/composition/cli.ts`, `v2/deploy/ops/src/composition/config.ts`, `v2/deploy/ops/test/unit/runbooks.spec.ts`, `v2/deploy/ops/test/unit/host-install.spec.ts`, `v2/deploy/host/host-files.txt`, `v2/deploy/host/install-host.sh`, `v2/deploy/host/uninstall-host.sh` (plan 10)
- Test: `v2/deploy/ops/test/unit/hardening-cli.spec.ts`, `v2/deploy/ops/test/unit/hardening-units.spec.ts`

**Interfaces:**
- Consumes: the use cases of Tasks 14–18; plan 10's composition root (`main`, `USAGE`, `report`, `flag`, `loadBackup`, `restic`, `NOT_CONFIGURED_RESTIC`, `TarAgePackager`, `CliHostProbe`, `HttpMonitorClient`, `NodeRandom`, `BackupUseCases`), `HOST_PATHS`, the host install's manifest loop.
- Produces: the five commands of C14-9 on `jeeta-ops`; `HOST_PATHS.soak = '/var/lib/jeeta/soak'`, `HOST_PATHS.drills = '/var/lib/jeeta/drills'`; the units `jeeta-soak-sample.{service,timer}` (enabled and started by `install-host.sh`) and `jeeta-power-drill.service` (enabled, never started at install); the manifest grows from 15 to 18 rows.

- [ ] **Step 1: Write the failing tests**

`v2/deploy/ops/test/unit/hardening-cli.spec.ts`:

```ts
// v2/deploy/ops/test/unit/hardening-cli.spec.ts — the command line of plan 14 (C14-9): its usage lines, and a usage error
// (exit 2, nothing touched) for an unknown service, sub-command, probe kind or a missing window.
import { main, USAGE } from '../../src/composition/cli';
import { HOST_PATHS } from '../../src/composition/config';

describe('jeeta-ops plan 14 commands', () => {
  it('lists every command of plan 14', () => {
    for (const line of [
      '  secrets rotate auth|mail|monitor|conversation|phone', '  verify-restore [--wait-probe EMAIL|WHATSAPP|INSTAGRAM]',
      '  alert-review --since <ISO> [--until <ISO>]', '  soak start [--hours 72] [--tail-hours 120] | sample | status | report',
      '  power-drill arm | record | report [--power-on-at <ISO>]',
    ]) expect(USAGE).toContain(line);
    expect([HOST_PATHS.soak, HOST_PATHS.drills]).toEqual(['/var/lib/jeeta/soak', '/var/lib/jeeta/drills']);
  });
  it('a wrong argument is the usage and exit 2', async () => {
    const err = jest.spyOn(process.stderr, 'write').mockImplementation(() => true);
    try {
      for (const argv of [['secrets', 'rotate', 'gateway'], ['secrets', 'rotate'], ['soak', 'begin'], ['alert-review'], ['alert-review', '--until', '2026-10-01T00:00:00Z'],
        ['verify-restore', '--wait-probe', 'SMS'], ['verify-restore', 'now'], ['power-drill'], ['power-drill', 'cut']]) {
        expect(await main(argv)).toBe(2);
      }
      expect(err).toHaveBeenLastCalledWith(`${USAGE}\n`);
    } finally {
      err.mockRestore();
    }
  });
});
```

`v2/deploy/ops/test/unit/hardening-units.spec.ts`:

```ts
// v2/deploy/ops/test/unit/hardening-units.spec.ts — plan 14's units (C14-9): installed and removed through the manifest,
// each runs a real jeeta-ops command, the soak samples every minute, the power-drill recorder runs only while armed.
import { readFileSync } from 'node:fs';
import path from 'node:path';
import { USAGE } from '../../src/composition/cli';
import { HOST_PATHS } from '../../src/composition/config';

const V2 = path.join(__dirname, '..', '..', '..', '..');
const read = (rel: string): string => readFileSync(path.join(V2, rel), 'utf8');
const UNITS = ['jeeta-soak-sample.service', 'jeeta-soak-sample.timer', 'jeeta-power-drill.service'];

describe('plan 14 units', () => {
  it('the manifest installs the three units; install enables them, uninstall disables them', () => {
    const manifest = read('deploy/host/host-files.txt');
    for (const u of UNITS) expect(manifest).toContain(`0644 root:root deploy/systemd/${u} /etc/systemd/system/${u}`);
    const install = read('deploy/host/install-host.sh');
    expect(install).toMatch(/systemctl enable --now [^\n]*\\\n[^\n]*jeeta-soak-sample\.timer/);
    expect(install).toContain('systemctl enable jeeta-power-drill.service');
    expect(install).not.toContain('enable --now jeeta-power-drill');            // never run at install time
    const uninstall = read('deploy/host/uninstall-host.sh');
    for (const u of ['jeeta-soak-sample.timer', 'jeeta-power-drill.service']) expect(uninstall).toContain(u);
  });
  it('each service runs an existing jeeta-ops command; the soak every minute; the recorder only while armed', () => {
    const exec = (u: string): string => /ExecStart=\/usr\/local\/sbin\/jeeta-ops (.+)/.exec(read(`deploy/systemd/${u}`))?.[1] ?? '';
    expect([exec('jeeta-soak-sample.service'), exec('jeeta-power-drill.service')]).toEqual(['soak sample', 'power-drill record']);
    expect(USAGE).toContain('  soak start [--hours 72] [--tail-hours 120] | sample | status | report');
    expect(USAGE).toContain('  power-drill arm | record | report [--power-on-at <ISO>]');
    expect(read('deploy/systemd/jeeta-soak-sample.timer')).toMatch(/^OnCalendar=\*-\*-\* \*:\*:00$/m);
    const drill = read('deploy/systemd/jeeta-power-drill.service');
    expect(drill).toContain(`ConditionPathExists=${HOST_PATHS.drills}/power-loss.armed`);
    expect(drill).toMatch(/^TimeoutStartSec=1200$/m);
    expect(drill).toMatch(/^WantedBy=multi-user\.target$/m);
  });
});
```

- [ ] **Step 2: Run them and see them fail**

Run from `v2/`: `pnpm --filter @jeeta/ops exec jest --config jest.config.cjs test/unit/hardening-cli.spec.ts test/unit/hardening-units.spec.ts`
Expected: FAIL — `expect(received).toContain(expected)` for the first usage line, `HOST_PATHS.soak` undefined, and
`ENOENT … deploy/systemd/jeeta-soak-sample.service`.

- [ ] **Step 3: Wire the commands and install the units**

`v2/deploy/ops/src/composition/config.ts` — in `HOST_PATHS`, after `  erasureLog: '/var/lib/jeeta/conversation/erasure-log.jsonl',` insert:

```ts
  /** Plan 14 (C14-9): the soak's state and minute samples, and the drills' records (root 0700). */
  soak: '/var/lib/jeeta/soak',
  drills: '/var/lib/jeeta/drills',
```

`v2/deploy/ops/src/composition/cli.ts` — nine edits (before → after):

1. `import { HOST_JOBS, type HostJobStatus } from '@jeeta/contracts';` →

```ts
import { HOST_JOBS, PROBE_KINDS, type HostJobStatus, type ProbeKind } from '@jeeta/contracts';
import { AlertReviewUseCase } from '../application/alert-review.use-case';
```

2. After `import { opsError, type Logger, type OpsResult, type Restic } from '../application/ports';` insert
   `import { PowerDrillUseCase } from '../application/power-drill.use-case';`; after
   `import { RestoreUseCase } from '../application/restore.use-case';` insert
   `import { ROTATABLE_SERVICES, RotateKeyUseCase, type RotatableService } from '../application/rotate-key.use-case';`; after
   `import { SecretsUseCase } from '../application/secrets.use-case';` insert `import { SoakUseCase } from '../application/soak.use-case';`;
   after `import { UpdateUseCase } from '../application/update.use-case';` insert:

```ts
import { VerifyRestoreUseCase } from '../application/verify-restore.use-case';
import { renderAlertReview } from '../domain/alert-review';
```

3. In `USAGE`, after the line `  secrets init [--release <jeeta2-tag>] | check | put <id>    (put reads the value from standard input)` insert
   `  secrets rotate auth|mail|monitor|conversation|phone         a new key in the ring, then every sealed value re-sealed (plan 14)`;
   after `  restore --snapshot <id|latest> --confirm <active jeeta2-tag>` insert
   `  verify-restore [--wait-probe EMAIL|WHATSAPP|INSTAGRAM]      the clean-machine drill's checks on this machine (plan 14)`;
   after `  disk-budget` insert:

```text
  alert-review --since <ISO> [--until <ISO>]                  the monitor's alarms over a window, with what to tune (plan 14)
  soak start [--hours 72] [--tail-hours 120] | sample | status | report    the 72-hour soak (plan 14)
  power-drill arm | record | report [--power-on-at <ISO>]     the power-loss drill (plan 14)
```

4. After `  const scopes = async (): Promise<SecretScope[]> => ((await phone.installed()) ? ['stack', 'phone'] : ['stack']);` insert
   `  const monitor = new HttpMonitorClient();`, and in the `UpdateUseCase` dependencies replace `monitor: new HttpMonitorClient(),` with `monitor,`.
5. Before `  const provisionImage = async (tag: string | null): Promise<string | null> => {` insert:

```ts
  const backups = async (): Promise<BackupUseCases> => {
    const b = await loadBackup().catch(() => null);
    return new BackupUseCases({
      db, files, restic: b === null ? NOT_CONFIGURED_RESTIC : await restic(), packager: new TarAgePackager(run), jobs, releases, clock, logger,
      paths: { staging: HOST_PATHS.staging, erasureLog: HOST_PATHS.erasureLog }, ageRecipient: b?.JEETA_BACKUP_AGE_RECIPIENT ?? null,
    });
  };
  const soak = new SoakUseCase({ files, monitor, db, releases, clock, logger, dir: HOST_PATHS.soak });
```

6. In `case 'secrets'`, after the `put` line insert:

```ts
      if (sub === 'rotate' && (ROTATABLE_SERVICES as readonly string[]).includes(rest[0] ?? '')) {
        const r = await new RotateKeyUseCase({ compose, phone, monitor, files, random: new NodeRandom(), releases, backup: await backups(), clock, sleeper, logger }).execute(rest[0] as RotatableService);
        return report(r, (v) => [`rotated ${v.service}: current key ${v.kid}, ${v.keysInRing} keys in the ring`, ...v.rewrap, ...v.check].join('\n'));
      }
```

7. In `case 'backup'`, delete the line `      const b = await loadBackup().catch(() => null);` and replace the four lines that build
   `const uc = new BackupUseCases({ … });` with `      const uc = await backups();` (one construction for both commands).
8. Before `    case 'audit': {` insert:

```ts
    case 'verify-restore': {
      const kind = flag([sub ?? '', ...rest], '--wait-probe');
      if (sub !== undefined && (sub !== '--wait-probe' || kind === null || !(PROBE_KINDS as readonly string[]).includes(kind))) break;
      const r = await new VerifyRestoreUseCase({ compose, monitor, phone, releases, clock, sleeper, logger }).execute({ waitProbe: kind as ProbeKind | null });
      if (!r.ok) return report(r, () => '');
      process.stdout.write(`${r.value.lines.join('\n')}\n${r.value.ok ? 'verify-restore: OK' : 'verify-restore: FAILED'}\n`);
      return r.value.ok ? 0 : 1;
    }
    case 'alert-review': {
      const args = [sub ?? '', ...rest];
      const since = flag(args, '--since');
      if (since === null) break;
      const r = await new AlertReviewUseCase({ db }).execute({ since, until: flag(args, '--until') ?? clock.wallNowIso() });
      return report(r, (v) => renderAlertReview(v).trimEnd());
    }
    case 'soak': {
      if (sub === 'start') {
        const hours = Number(flag(rest, '--hours') ?? '72');
        const tailHours = Number(flag(rest, '--tail-hours') ?? '120');
        return report(await soak.start({ hours, tailHours }), (s) => `soak ${s.id} started: ${s.hours} h, then the adb tail to ${s.hours + s.tailHours} h; do not touch the system (runbook soak-test.md)`);
      }
      if (sub === 'sample') { process.stdout.write(`${await soak.sample()}\n`); return 0; }
      if (sub === 'status' || sub === 'report') {
        const r = await soak.report();
        if (!r.ok) return report(r, () => '');
        process.stdout.write(r.value.text);
        if (sub === 'status') return 0;
        return r.value.verdict.verdict === 'PASS' ? 0 : r.value.verdict.verdict === 'INCOMPLETE' ? 3 : 1;
      }
      break;
    }
    case 'power-drill': {
      const drill = new PowerDrillUseCase({ files, monitor, phone, probe: new CliHostProbe(run), clock, sleeper, logger, dir: HOST_PATHS.drills });
      if (sub === 'arm') {
        process.stdout.write(`armed at ${await drill.arm()}: cut the power at the wall now, wait 60 s, restore it and note the time on a network-synced clock (runbook power-loss-drill.md)\n`);
        return 0;
      }
      if (sub === 'record') return report(await drill.record(), (v) => (v === 'NOT_ARMED' ? 'not armed: nothing to record' : `recorded: green ${v.allGreenAt ?? 'never'}, phone ready ${v.phoneReadyAt ?? 'never'}`));
      if (sub === 'report') {
        const r = await drill.report(flag(rest, '--power-on-at'));
        if (!r.ok) return report(r, () => '');
        process.stdout.write(`${r.value.verdict.lines.join('\n')}\npower-loss drill: ${r.value.verdict.verdict}\n`);
        return r.value.verdict.verdict === 'PASS' ? 0 : 1;
      }
      break;
    }
```

9. Nothing else changes: `default: break;` and the usage exit 2 stay.

`v2/deploy/ops/test/unit/runbooks.spec.ts` (plan 10) — the expected command list becomes:
`    expect([...COMMANDS].sort()).toEqual(['alert-review', 'audit', 'backup', 'disk-budget', 'drill', 'env', 'fetch', 'power-drill', 'release', 'restore', 'secrets', 'soak', 'status', 'update', 'verify-restore']);`

The units:

`v2/deploy/systemd/jeeta-soak-sample.service`:

```ini
# v2/deploy/systemd/jeeta-soak-sample.service (plan 14 C14-9): one sample of the monitor's snapshot for a running soak;
# a no-op without one (spec B7). Reads only: GET /snapshot on the loopback, files under /var/lib/jeeta/soak.
[Unit]
Description=Jeeta v2 soak sample (spec B7)
After=docker.service
[Service]
Type=oneshot
ExecStart=/usr/local/sbin/jeeta-ops soak sample
TimeoutStartSec=50
NoNewPrivileges=yes
PrivateTmp=yes
ProtectHome=yes
ProtectSystem=full
```

`v2/deploy/systemd/jeeta-soak-sample.timer`:

```ini
# v2/deploy/systemd/jeeta-soak-sample.timer (plan 14 C14-9): every minute.
[Unit]
Description=Jeeta v2 soak sample every minute
[Timer]
OnCalendar=*-*-* *:*:00
AccuracySec=1s
Persistent=false
[Install]
WantedBy=timers.target
```

`v2/deploy/systemd/jeeta-power-drill.service`:

```ini
# v2/deploy/systemd/jeeta-power-drill.service (plan 14 C14-9): after a power cut armed with `jeeta-ops power-drill arm`,
# watches the monitor's snapshot from boot for at most 15 minutes and records when every service and the phone were
# back (spec §12.7). Runs only while the marker exists; it removes the marker. It measures, it never helps.
[Unit]
Description=Jeeta v2 power-loss drill recorder (spec §12.7)
ConditionPathExists=/var/lib/jeeta/drills/power-loss.armed
Wants=docker.service
After=docker.service network-online.target
[Service]
Type=oneshot
ExecStart=/usr/local/sbin/jeeta-ops power-drill record
TimeoutStartSec=1200
NoNewPrivileges=yes
PrivateTmp=yes
ProtectHome=yes
ProtectSystem=full
[Install]
WantedBy=multi-user.target
```

`v2/deploy/host/host-files.txt` — after the row of `jeeta-erasure-log-ship.timer` insert:

```text
0644 root:root deploy/systemd/jeeta-soak-sample.service /etc/systemd/system/jeeta-soak-sample.service
0644 root:root deploy/systemd/jeeta-soak-sample.timer /etc/systemd/system/jeeta-soak-sample.timer
0644 root:root deploy/systemd/jeeta-power-drill.service /etc/systemd/system/jeeta-power-drill.service
```

`v2/deploy/host/install-host.sh` — replace the two lines

```bash
systemctl enable --now jeeta-backup-physical.timer jeeta-backup-logical.timer jeeta-backup-offsite.timer \
  jeeta-restore-drill.timer jeeta-erasure-log-ship.timer jeeta-erasure-log-ship.path
```

with:

```bash
systemctl enable --now jeeta-backup-physical.timer jeeta-backup-logical.timer jeeta-backup-offsite.timer \
  jeeta-restore-drill.timer jeeta-erasure-log-ship.timer jeeta-erasure-log-ship.path jeeta-soak-sample.timer
systemctl enable jeeta-power-drill.service   # runs at boot only while a power-loss drill is armed (plan 14)
```

`v2/deploy/host/uninstall-host.sh` — in the loop of the step "timers and the path unit", replace
`  jeeta-erasure-log-ship.timer jeeta-erasure-log-ship.path; do` with
`  jeeta-erasure-log-ship.timer jeeta-erasure-log-ship.path jeeta-soak-sample.timer jeeta-power-drill.service; do`.

`v2/deploy/ops/test/unit/host-install.spec.ts` (plan 10) — `    expect(manifest).toHaveLength(15);` → `    expect(manifest).toHaveLength(18);`.

- [ ] **Step 4: Run them and see them pass**

Run from `v2/`: `pnpm --filter @jeeta/ops test && pnpm typecheck && pnpm lint && bash -n deploy/host/install-host.sh && bash -n deploy/host/uninstall-host.sh`
Expected: every suite passes — `hardening-cli.spec.ts` 2, `hardening-units.spec.ts` 2, plan 10's `runbooks.spec.ts`,
`host-install.spec.ts` and `cli.spec.ts` unchanged otherwise; `pnpm typecheck`, `pnpm lint` and both `bash -n` silent.

Run from `v2/`: `pnpm --filter @jeeta/ops test:ops`
Expected: plan 10's Docker lane green, including `install-host.ops.spec.ts` (the install cycle now installs, enables and
removes the three new units).

- [ ] **Step 5: Commit**

```bash
cd .. && git add v2/deploy/ops/src/composition/cli.ts v2/deploy/ops/src/composition/config.ts v2/deploy/ops/test/unit/runbooks.spec.ts \
  v2/deploy/ops/test/unit/host-install.spec.ts v2/deploy/ops/test/unit/hardening-cli.spec.ts v2/deploy/ops/test/unit/hardening-units.spec.ts \
  v2/deploy/systemd/jeeta-soak-sample.service v2/deploy/systemd/jeeta-soak-sample.timer v2/deploy/systemd/jeeta-power-drill.service \
  v2/deploy/host/host-files.txt v2/deploy/host/install-host.sh v2/deploy/host/uninstall-host.sh \
  && git commit -m "feat(v2-ops): wire rotate, alert-review, soak, power-drill and verify-restore with their units" && cd v2
```

### Task 20: The complete runbook set of spec §12.8

**Files:**
- Create: `v2/docs/runbooks/phone-recovery.md`, `v2/docs/runbooks/mailbox-connect.md`, `v2/docs/runbooks/app-update-window.md`, `v2/docs/runbooks/account-restriction.md`, `v2/docs/runbooks/official-api-migration.md`, `v2/docs/runbooks/erasure-request.md`, `v2/docs/runbooks/README.md`
- Modify: `v2/docs/runbooks/incident-response.md` (plan 10)
- Test: `v2/deploy/ops/test/unit/runbook-set.spec.ts`

**Interfaces:**
- Consumes: `USAGE` (Task 19); the runbooks of earlier plans, by file name: `machine-setup.md`, `daily-check.md`, `incident-response.md`, `dead-letters.md`, `release-and-update.md`, `backup-and-restore.md` (plan 10), `phone-setup.md` (plan 05), `phone-messaging.md` (plan 11), `operator-2fa-recovery.md` (plan 02), `global-stop.md` (plan 07), `console-access.md` (plan 04); and of this plan: `secret-key-rotation.md` (Task 14), `alert-tuning.md` (15), `soak-test.md` (16), `power-loss-drill.md` (17), `clean-machine-drill.md` (18); the console labels of plans 09 and 11 (Kurulum, Telefon, Konuşmalar, **Bağla ve doğrula**, **Kaydet ve doğrula**, **Duraklat**, **Kipi değiştir**, **Durdurmayı kaldır ve otomatiğe al**, **Sürümü doğrula**, **Kurtarma adımı**, **Kurtarma adımını çalıştır**, **Kişiyi sil** with its dialog "Kişiyi kalıcı olarak sil", its checkbox "Bu kişinin bütün konuşmalarını ve mesajlarını kalıcı olarak silmek istiyorum." and **Sil** — plan 09 `ContactActions.tsx`; plan 09's Kurulum warning `M365_IMAP_HINT` = `Microsoft 365 parola ile IMAP girişini kapatıyor; bu kutu için XOAUTH2 desteği (sonraki faz) gerekir.`, shown for the IMAP host `outlook.office365.com`); `jeeta-phone usb locate` (Task 7); the erasure of contracts §6.3 (`v2.conversation.cmd.erase-contact`, the confirmations `mail.erasure-completed`, `phone.erasure-completed`, `agent.erasure-completed`, the K1 check `conversation.erasure` with `erasureUnconfirmed`, `erasureOldestUnconfirmedAgeMs`, P2 past 600000 ms) and the `recovery.activeRung` metric (Task 5, C14-4).
- Produces: the index `README.md` (one row per spec §12.8 item, the erasure request of spec §10.4, the drills and their evidence files); the five runbooks the set lacked (`mailbox-connect.md` with the Microsoft 365 warning of plan 09's Kurulum, `M365_IMAP_HINT`, and the XOAUTH2 phase of spec §16 for the owner) and `erasure-request.md` (spec §10.4 "Runbook, silme talebinde sohbetin uygulamadan ve postanın kutudan da silinmesini ister"); the test that keeps every runbook honest.

The app menu paths in `account-restriction.md` §3 are those of the English-language apps on the day of writing and are
not in any recording (UNVERIFIED): the runbook tells the owner to follow the app's own names if they changed.

- [ ] **Step 1: Write the failing test**

`v2/deploy/ops/test/unit/runbook-set.spec.ts`:

```ts
// v2/deploy/ops/test/unit/runbook-set.spec.ts — the complete runbook set of spec §12.8 (plan 14): the index has a row for
// each of the fourteen items and for the erasure request (spec §10.4), and every link resolves; the erasure runbook
// drives erase-contact, watches its P2 check and asks for the source copies; the mailbox runbook carries the console's
// Microsoft 365 warning and sends the XOAUTH2 phase to the owner (spec §7.2, §16); every runbook in the directory names only
// existing jeeta-ops commands and sub-commands and holds no address, phone number or key material (spec §10.6).
import { existsSync, readdirSync, readFileSync } from 'node:fs';
import path from 'node:path';
import { USAGE } from '../../src/composition/cli';

const DIR = path.join(__dirname, '..', '..', '..', '..', 'docs', 'runbooks');
const read = (name: string): string => readFileSync(path.join(DIR, name), 'utf8');
const COMMANDS = new Set(USAGE.split('\n').slice(1).map((l) => l.trim().split(/\s+/)[0]).filter((w): w is string => w !== undefined && /^[a-z-]+$/.test(w)));
const SUBCOMMANDS: Record<string, readonly string[]> = {
  secrets: ['init', 'check', 'put', 'rotate'], backup: ['init', 'physical', 'logical', 'offsite', 'erasure-log'],
  soak: ['start', 'sample', 'status', 'report'], 'power-drill': ['arm', 'record', 'report'], env: ['init', 'check'],
};
const ITEMS = [
  'Makine kurulumu', 'Telefon kurulumu', 'Posta kutusu bağlama', 'Gündelik bakış', 'Olay müdahalesi', 'Ölü mektup',
  'Uygulama güncelleme penceresi', 'Migrasyon geri alma', 'Yedekten geri yükleme', 'Sır kutusu anahtarı döndürme',
  'Operatör 2FA kurtarma', 'Genel durdurma', 'Hesap kısıtlaması ve sohbet dışa aktarma', "Telefon kanalını resmî API'ye taşıma",
];
/** Not a §12.8 item, but spec §10.4 asks a runbook for it. */
const EXTRA = ['Silme talebi'];
const PLAN14 = ['secret-key-rotation', 'alert-tuning', 'soak-test', 'power-loss-drill', 'clean-machine-drill', 'phone-recovery',
  'mailbox-connect', 'app-update-window', 'account-restriction', 'official-api-migration', 'erasure-request'];
const ALL = readdirSync(DIR).filter((f) => f.endsWith('.md'));

describe('the runbook set (spec §12.8)', () => {
  it('the index has one row per §12.8 item and for the erasure request, each with a runbook, and every link resolves', () => {
    const index = read('README.md');
    for (const item of [...ITEMS, ...EXTRA]) expect(index).toMatch(new RegExp(`^\\| ${item.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')} \\| \\[[a-z0-9-]+\\.md\\]`, 'm'));
    const links = [...index.matchAll(/\]\(([a-z0-9-]+\.md)\)/g)].map((m) => m[1] ?? '');
    expect(links.length).toBeGreaterThanOrEqual(ITEMS.length);
    for (const l of links) expect(existsSync(path.join(DIR, l))).toBe(true);
    for (const r of PLAN14) expect(links).toContain(`${r}.md`);
  });
  it('the erasure runbook drives erase-contact, watches its P2 check and asks for the copies in the apps and the mailbox (spec §10.4)', () => {
    const text = read('erasure-request.md');
    for (const s of ['**Kişiyi sil**', 'v2.conversation.cmd.erase-contact', 'mail.erasure-completed', 'phone.erasure-completed',
      'agent.erasure-completed', '`conversation.erasure`', '**P2**', 'delete', '**INBOX**', '**Sent**', '12 months', 'erasure log']) expect(text).toContain(s);
  });
  it('the mailbox runbook warns that Microsoft 365 needs the XOAUTH2 phase and sends that decision to the owner (spec §7.2, §16)', () => {
    const text = read('mailbox-connect.md');
    // the exact text of plan 09's console warning (M365_IMAP_HINT), so the operator recognises it on the screen
    for (const s of ['Microsoft 365 parola ile IMAP girişini kapatıyor; bu kutu için XOAUTH2 desteği (sonraki faz) gerekir.',
      '`outlook.office365.com`', 'raise the XOAUTH2 phase (spec §16) with the owner']) expect(text).toContain(s);
  });
  it.each(ALL)('%s names only jeeta-ops commands and sub-commands that exist', (name) => {
    for (const m of read(name).matchAll(/jeeta-ops ([a-z-]+)(?: ([a-z-]+))?/g)) {
      const [command, sub] = [m[1] ?? '', m[2]];
      expect(COMMANDS.has(command)).toBe(true);
      if (sub !== undefined && SUBCOMMANDS[command] !== undefined && !sub.startsWith('-')) expect(SUBCOMMANDS[command]).toContain(sub);
    }
  });
  it.each(ALL)('%s carries no address, phone number or key material', (name) => {
    const text = read(name);
    expect(text.match(/[A-Za-z0-9._%+-]+@(?!example\.)[A-Za-z0-9-]+\.[A-Za-z]{2,}/g)).toBeNull();
    expect(text.match(/\+\d{10,15}/g)).toBeNull();
    expect(text.match(/\b(?:SU[A-Z2-7]{56}|AGE-SECRET-KEY-1[0-9A-Z]+|ghp_[A-Za-z0-9]{20,}|[a-z0-9-]{1,32}:[A-Za-z0-9+/]{43}=)\b/g)).toBeNull();
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run from `v2/`: `pnpm --filter @jeeta/ops exec jest --config jest.config.cjs test/unit/runbook-set.spec.ts`
Expected: FAIL — `ENOENT: no such file or directory, open '…/docs/runbooks/README.md'`.

- [ ] **Step 3: Write the runbooks and the index**

`v2/docs/runbooks/phone-recovery.md`:

````markdown
# Runbook: phone recovery (telefon kurtarma)

Spec §9.5 (L0–L4), §12.1–§12.3, §12.8 ("kırmızıysa ne yap" for the phone); contracts §6.5(e) "Self-healing" with
plan 14 C14-3 to C14-5. Owner: the operator. The phone service repairs most faults by itself; this runbook says what it
tries, how to give it the USB rungs, what to do when it hands over to you, and the hardware checks to run once.

## 1. What the phone does by itself

Every second the ladder looks at the phone; the Telefon screen and the `phone.device` ring show it
(`recovery.state`, `recovery.trigger`, `recovery.lastRung`, `recovery.activeRung`):

| When | It runs, in order (and waits) |
|---|---|
| the phone is absent or offline for 10 s | reconnect adb (30 s) → restart the adb server (30 s) → re-authorise the USB device (30 s, if configured) → power-cycle the hub port (60 s, if configured) |
| the phone is online but not ready, or the screen cannot be read on both UI paths, for 60 s | wake the screen (15 s) → restart UI automation (30 s) → restart the Appium server (30 s) → reboot the phone (at most 3 a day, if enabled) |
| the Appium server down for 15 s | restart the Appium server |

Every rung at most 3 times an hour. A rung that is not configured on this machine is skipped. It never acts on a phone
that is `unauthorized`, hot (thermal ≥ moderate) or at 20 % battery or less: `recovery.state` is then `human`. After its
last rung it stops (`exhausted`) until the phone is healthy again. Every rung is in the phone's journal and on the
incident page; a failed attempt counts toward the limits like a successful one.

A USB loss longer than 30 s pages as the P1 `monitor.device-lost` (spec §10.5). While the ladder's own port power cycle
or reboot runs, the ring shows `recovery.activeRung: USB_POWER_CYCLE` or `REBOOT_DEVICE` and the monitor holds that
count back for at most 180 s: the phone may be away during that time without paging you. If it is not back by then the
recovery failed and the P1 comes; the incident page shows the rung that ran (§4).

## 2. Give it the USB rungs (once, and after changing the hub or the port)

You need a USB hub with per-port power switching that uhubctl supports (spec §12.2), the phone on one of its ports.

```bash
sudo -u jeeta-phone jeeta-phone usb locate
```

It prints the three `PHONE_USB_*` lines for `/etc/jeeta/phone/phone.env` and the udev rule for the hub. As root:

```bash
sudoedit /etc/jeeta/phone/phone.env       # paste PHONE_USB_SYSFS_DEVICE, PHONE_USB_HUB_LOCATION, PHONE_USB_HUB_PORT
sudo -u jeeta-phone jeeta-phone usb locate --udev | sudo tee /etc/udev/rules.d/52-jeeta-usb-hub.rules
sudo udevadm control --reload && sudo udevadm trigger --subsystem-match=usb --action=change
sudo -u jeeta-phone uhubctl -l <PHONE_USB_HUB_LOCATION> -p <PHONE_USB_HUB_PORT>    # prints the port's status as jeeta-phone, no error
sudo systemctl restart jeeta-phone
```

The `phone.device` ring then shows `recovery.powerCycleAvailable: true` and `recovery.reauthorizeAvailable: true`. A phone
on a root port of the machine gets only the re-authorisation line: buy the hub. `PHONE_RECOVERY_REBOOT=disabled` (plan 14
Task 22) switches the reboot rung off on a phone that loses its adb authorisation when it restarts.

## 3. Run a rung by hand

Telefon → **Kurtarma adımı** → choose the rung → **Kurtarma adımını çalıştır**. The same limits apply (3 an hour, 3
reboots a day). A refusal names why: bu adım son bir saatte 3 kez çalıştı; telefon son 24 saatte 3 kez yeniden
başlatıldı; güç anahtarlı USB çoklayıcı ayarlanmamış; telefonun USB yolu ayarlanmamış; bu telefonda otomatik yeniden
başlatma kapalı.

## 4. When it hands over to you (`recovery.state: human` or `exhausted`)

| Reason | Do |
|---|---|
| `UNAUTHORIZED` | look at the phone: "Allow USB debugging?" — compare the fingerprint with `sudo awk '{print $1}' /var/lib/jeeta-phone/home/.android/adbkey.pub \| base64 -d \| md5sum` and accept with "Always allow from this computer" only if it matches; never for another computer. Then `sudo -u jeeta-phone jeeta-phone doctor` (item `adb-auth-persistent`) |
| `THERMAL` | take the phone out of its case, out of the sun; unplug it if it is swollen and replace it (spec R5) |
| `BATTERY_LOW` | check the charger, the cable and the hub's power supply; `phone.charging` on the board |
| `exhausted` (lost) | look at the cable, the hub's LED and power; plug the phone into another hub port (then §2 again) |
| `exhausted` (not ready) | look at the screen: a dialog, a stuck app; restart the phone by hand; `phone-messaging.md` §2 |

## 5. Hardware checks (once; again after a new phone, hub, cable or machine)

Do them in a quiet hour; record each result in `docs/v2/drills/<YYYY-MM-DD>-hardware-checks.md` (pass/fail, times).

| Check | Do | Pass |
|---|---|---|
| X1 adb server | run the rung `RESTART_ADB_SERVER` (§3) | `phone.adb-server` green within 10 s; the phone `ready` within 30 s |
| X2 re-authorise | run `USB_REAUTHORIZE` five times, 1 minute apart | the phone leaves and is `ready` again within 30 s at least 4 times of 5 |
| X3 power cycle | run `USB_POWER_CYCLE`, watch the hub port's LED | the LED goes off for about 3 s; the phone `ready` again within 30 s; §2's `uhubctl` status command shows the port powered |
| X4 pulled cable | pull the phone's cable for 2 minutes, then plug it back | the board shows `recovery.trigger: DEVICE_LOST` and the rungs in §1's order; after plugging back `ready` within 30 s, `recovery.lastRecovered: DEVICE_LOST`, no human |
| X5 reboot | run `REBOOT_DEVICE` | away within 30 s; `ready` within 3 minutes with the apps started by themselves (`phone.app` rings green); still authorised; a phone probe from the board passes. A reboot you start by hand is not the ladder's: `recovery.activeRung` stays null and `monitor.device-lost` pages after 30 s as for any loss — acknowledge it; only a reboot the ladder starts (§1) is held back |
| X6 unauthorized | Developer options → "Revoke USB debugging authorizations", then accept again as in §4 | while revoked: `recovery.state: human`, `recovery.human: UNAUTHORIZED`, no rung in the journal; after accepting: `ready` |
````

`v2/docs/runbooks/mailbox-connect.md`:

```markdown
# Runbook: connecting a mailbox (posta kutusu bağlama)

Spec §7.2 ("Posta kutusu türü", "v1 ile aynı kutuyu paylaşma yasağı"), §7.6 "Bağımsızlık kuralı", §12.8; contracts §6.2
(D208). Owner: the operator, in the console (Kurulum). The passwords go only into the console form: sealed in the
database at once, never in a file, a ticket or a chat.

## 1. The business mailbox

1. At the provider: IMAP on; an **app password** for v2 (never the account's own password); note the IMAP and SMTP host,
   port and TLS mode from the provider's help page.
2. **Microsoft 365** (IMAP host `outlook.office365.com`): v2 logs in to IMAP with a password, and Microsoft 365 has
   switched password IMAP off (spec §7.2 "Posta kutusu türü"). Kurulum shows the warning
   `Microsoft 365 parola ile IMAP girişini kapatıyor; bu kutu için XOAUTH2 desteği (sonraki faz) gerekir.` as soon as
   you enter that host, and **Bağla ve doğrula** then fails with an IMAP login error. Do not try other passwords: stop
   here and raise the XOAUTH2 phase (spec §16) with the owner — a business mailbox at Microsoft 365 needs that phase
   brought forward before it can be connected (spec §7.2). Record the provider and the date of the decision in the
   owner's notes; no address.
3. Make sure v1 does **not** read this mailbox (spec §7.2): the console asks you to confirm it; until you do, it refuses
   (`Bu posta kutusunun eski sisteme bağlı olmadığını onaylayın.`).
4. Kurulum → posta kutuları: address, display name, IMAP and SMTP settings, the app password for both → **Bağla ve
   doğrula**. The card "Posta kutusu sağlığı" turns green (IMAP login, SMTP login) and the mailbox is `ACTIVE`.
5. Mail that was already in the box when you connected it is not answered by the AI (`posta kutusu ilk bağlandığında
   okunan eski bir posta`): it waits in "insan bekliyor".

## 2. The probe mailbox

The e-mail probe writes from a second mailbox at **another provider** (spec §7.6: the probe must not share the business
mailbox's fate). Create it at that provider with an app password — not at Microsoft 365: its IMAP login fails for the
same reason as in §1 step 2; Kurulum → prob → posta kutusu: address and app
password. On the business mailbox's card: **Prob adresi** → **Prob adresini kaydet**; then **Prob posta kutusu** (its
login) → **Kaydet ve giriş yap**. The console refuses the same provider (`Bu posta kutusu iş posta kutusundan farklı bir
sağlayıcıda olmalı (alarm e-postası ve prob kutusu için).`). Within one probe cadence (20 minutes) the board's e-mail probe row shows a passed run.

## 3. Changing a password, pausing, removing

- New app password: the mailbox's card → the password fields → **Kaydet ve doğrula**.
- Pause (no sends; reading continues): **Duraklat**; resume from the same card; **Doğrula** re-checks both logins.
- Remove: the mailbox stops; its history stays until erasure. Remove the app password at the provider too.

## 4. If it is red

`mail.imap-session`, `mail.smtp-*`: `incident-response.md` §2. A provider that rejects the app password → a new one (§3);
a Microsoft 365 mailbox that never logs in → §1 step 2 (the XOAUTH2 phase, spec §16, with the owner).
```

`v2/docs/runbooks/app-update-window.md`:

```markdown
# Runbook: the weekly app update window (uygulama güncelleme penceresi)

Spec §7.5 "Sürüm kapısı" ("Güncelleme, gözetimli haftalık pencerede yapılır"; retail Android cannot roll an app back),
§12.3, R2, §12.8. Owner: the operator, once a week, in a quiet hour, with the phone in front of you. Automatic updates of
the four apps and of the system stay **off** (`phone-setup.md`; `jeeta-phone doctor` asks every 90 days).

## 1. Before

- Every ring green; no send in progress (Telefon: the queue empty).
- Read the release notes of v2: if a release just added fixtures for a newer app version, that version is already
  proven — update to exactly that one when the store offers it.

## 2. Update one app at a time

1. Telefon → **Duraklat** (no automatic send while you touch the phone).
2. On the phone: Play Store → the app → Update. One app only.
3. Telefon → put the device back to automatic. Within 60 s the version gate sees the new version:
   - the **business** app (`com.whatsapp.w4b`, `com.instagram.android`) goes to **kanarya**: automation sends only the
     probe's turns; every send to a customer is refused (`UNVALIDATED_APP_VERSION`) — answer customers from the phone by
     hand until it is validated;
   - a **probe** app (`com.whatsapp`, `com.instagram.lite`) leaves the business channel alone: only that probe is
     `unknown` until 20 probe turns pass.
4. Start the canary series from the board (the canary button of the channel, plans 12 and 13): 20 probe turns at least
   3 minutes apart (100 for a package's first version).
5. When the series passed (≥ 99 % and no wrong send): Telefon → the version → **Sürümü doğrula**.

## 3. If the canary fails

The app cannot be rolled back. The channel stays in canary (customers answered by hand) until the driver handles the
new version: record and sanitise new screens (the channel's own runbook, written by plans 12 and 13), ship a release with them (`release-and-update.md`), run the canary again. Record the failure (version, which
step failed) in the deployment log.
```

`v2/docs/runbooks/account-restriction.md`:

````markdown
# Runbook: an account is restricted — and exporting the chats (hesap kısıtlaması ve sohbet dışa aktarma)

Spec §7.5 "Kısıtlama ekranı", §10.3 ("Kısıtlama ekranında dur", "Resmî API'ye geçiş"), R1, §12.8. Owner: the operator.

## 1. What already happened

When an app shows a restriction, a temporary block, a log-out or a verification request, the phone halts that channel at
once: nothing is sent from that account for **at least 24 hours**, a P1 alarm reached you, and the Telefon screen shows
the account **durduruldu** with the reason. v2 never appeals, never retries and never lifts the halt by itself.

## 2. Do

1. Do not try to "push through": no manual sends from that account in the console, no re-login loops.
2. On the phone, read the screen. If it asks you to verify (a code by SMS, a confirmation), do it **by hand**, once.
   If it shows a ban or a review, follow only the app's own procedure, by hand.
3. Before anything that could lose the history (a re-install, a new number), export the chats (§3).
4. Consider the official API now: a restriction is the trigger the spec names (`official-api-migration.md`).
5. After at least 24 hours, and only if the app works normally again: Telefon → the account → **Kipi değiştir** → a
   reason of at least 10 characters → **Durdurmayı kaldır ve otomatiğe al**. Watch the next sends.

## 3. Export the chats

The export holds customers' personal data (KVKK): it never goes into the repository, a ticket or a chat, and is kept
only encrypted.

- **WhatsApp Business**, per chat: open the chat → ⋮ → More → Export chat → Without media → save to the phone's
  Downloads. (The menu names are those of the English-language app on the day of writing; follow the app's own if
  they changed.)
- **Instagram**: Settings → Accounts Center → Your information and permissions → Download your information; Meta sends a
  download link to the account's e-mail.

To keep a copy on the machine: Telefon → **Duraklat**, then

```bash
sudo -u jeeta-phone /opt/jeeta-phone/android-sdk/platform-tools/adb pull /sdcard/Download/<file> /var/lib/jeeta-phone/home/
sudo sh -c 'age -r "$(sed -n "s/^JEETA_BACKUP_AGE_RECIPIENT=//p" /etc/jeeta/backup/backup.env)" -o /root/<file>.age /var/lib/jeeta-phone/home/<file>'
sudo rm /var/lib/jeeta-phone/home/<file>
```

and delete the plain file from the phone's Downloads. Only the offline age key opens the copy. Put the device back to
automatic afterwards.
````

`v2/docs/runbooks/official-api-migration.md`:

```markdown
# Runbook: moving a phone channel to the official API (telefon kanalını resmî API'ye taşıma)

Spec §10.3 "Resmî API'ye geçiş", R1, §12.8. Owner: the business owner — this re-opens the owner's decision 1(a) ("no
Meta API") and is never done without the owner's written approval. No plan of the current set builds it; this runbook
is how the decision is taken and how the phone channel is kept safe meanwhile.

## 1. When

- **Recommended:** after any warning or restriction (`account-restriction.md`); above 50 new inbound conversations a day.
- **Mandatory:** before v2 serves a second business, or before it is marketed as "WhatsApp automation".

## 2. Meanwhile

- Keep the channel in **yalnız insan** (HUMAN_ONLY) or paused if the restriction risk is high: customers are answered by
  hand from the phone; e-mail continues unchanged.
- Export the chats (`account-restriction.md` §3).

## 3. The decision record

Write it in the deployment log: the trigger, the date, the owner's approval, and per channel:

- **WhatsApp:** Cloud API in **coexistence** mode keeps the number and the app on the phone; it needs a Business
  Solution Provider (BSP). Note the BSP, its cost and the data it receives.
- **Instagram:** check whether the Messaging API needs app review for the business's own account (Meta's pages
  contradict each other; only a trial settles it).

## 4. What the separate plan must contain

A new adapter behind the channel gateway (it is keyed by channel and transport, so the core does not change); a webhook
route that Cloudflare Access lets through for that path only, with the gateway verifying Meta's signature; the probe
for the new transport; the phone channel of that app switched off for good once the official one is green.
```

`v2/docs/runbooks/erasure-request.md`:

```markdown
# Runbook: a request to erase a person (silme talebi)

Spec §10.4 "Silme talebi" ("Runbook, silme talebinde sohbetin uygulamadan ve postanın kutudan da silinmesini ister"),
§7.8 Konuşmalar; contracts §6.3 *Erasure* (`v2.conversation.cmd.erase-contact`). Owner: the operator. A customer asks —
by mail, by message or by phone — that their data be deleted. v2 deletes its own copies; the copies in the business
mailbox and in the apps on the phone are deleted by you, by hand. Never copy the request's text or the person's address
into a ticket, a chat or the deployment log.

## 1. Erase in v2

1. Konuşmalar → the person's conversation → **Kişiyi sil** → tick "Bu kişinin bütün konuşmalarını ve mesajlarını
   kalıcı olarak silmek istiyorum." → **Sil**. The console sends `v2.conversation.cmd.erase-contact`: the contact, the
   contacts merged into it and all their conversations and turns are deleted at once, a reply still waiting to go out is
   cancelled, and a record without content (ids and a keyed hash of the address) goes into the erasure log, which is
   also copied off the machine.
2. If the person wrote from more than one channel and those contacts were not merged, do it for each of them.
3. Write the date of the request and of the erasure in the deployment log — no name, address or text.

## 2. Check the three confirmations (within 10 minutes)

`mail`, `phone` and `agent` delete their own copies (mail's ledger rows, the phone's observations, intents and
evidence, the agent's attempt records) and confirm with `mail.erasure-completed`, `phone.erasure-completed` and
`agent.erasure-completed`. On the board the ring `conversation.erasure` shows `erasureUnconfirmed: 0` once all three
have arrived. A confirmation still missing after 10 minutes turns that ring red with a **P2**
(`erasureOldestUnconfirmedAgeMs` over 600000): usually the confirming service is down — follow `incident-response.md`
§2 for it; when it is green again it takes the erasure from its stream and confirms. Do not erase again: the record
waits for its confirmations.

## 3. Delete the copies in the apps and in the mailbox

v2 never deletes a chat in an app or a mail in the mailbox; it only makes sure that what is still there is never taken
in again (spec §10.4, tombstones). Deleting them is your step:

- **The phone (WhatsApp, Instagram):** Telefon → **Duraklat**. On the phone open the app, find the person's chat and
  delete it (WhatsApp: long-press the chat → Delete chat; Instagram: swipe left on the chat → Delete). The menu names
  are those of the English-language apps on the day of writing; follow the app's own if they changed. Put the device
  back to automatic.
- **The business mailbox:** in the provider's web client search for the person's address and delete their mails from
  **INBOX** and from **Sent** (v2's replies are there), then empty the provider's trash folder.

A later message from the same person starts a new contact (spec §10.4 "Kişi sonradan yeniden yazarsa bu yeni bir
kişidir").

## 4. What stays, and for how long

- The event streams forget the erasure's events by themselves within 72 hours.
- Database backups still hold the person until they expire — at most 12 months, as the privacy notice says. After a
  restore from such a backup the conversation service re-applies every record of the erasure log at start, before it
  reads any event, and the three confirmations are awaited again: after any restore check that `conversation.erasure`
  is green (`backup-and-restore.md`).
- The audit log keeps only that an erasure happened (`CONTACT_ERASED`, ids only).
```

`v2/docs/runbooks/README.md`:

```markdown
# v2 runbooks

The runbook set of spec §12.8, one row per item, and the drills of plan 14. Every runbook names only commands that exist
and holds no address, number, key or customer data (spec §10.6; `v2/deploy/ops/test/unit/runbook-set.spec.ts`).

| Spec §12.8 | Runbook |
|---|---|
| Makine kurulumu | [machine-setup.md](machine-setup.md) |
| Telefon kurulumu | [phone-setup.md](phone-setup.md), [phone-messaging.md](phone-messaging.md); each phone channel's own runbook (plans 12 and 13) sits in this directory |
| Posta kutusu bağlama | [mailbox-connect.md](mailbox-connect.md) |
| Gündelik bakış | [daily-check.md](daily-check.md) |
| Olay müdahalesi | [incident-response.md](incident-response.md), [phone-recovery.md](phone-recovery.md) |
| Ölü mektup | [dead-letters.md](dead-letters.md) |
| Uygulama güncelleme penceresi | [app-update-window.md](app-update-window.md) |
| Migrasyon geri alma | [release-and-update.md](release-and-update.md) §3 |
| Yedekten geri yükleme | [backup-and-restore.md](backup-and-restore.md), [clean-machine-drill.md](clean-machine-drill.md) |
| Sır kutusu anahtarı döndürme | [secret-key-rotation.md](secret-key-rotation.md) |
| Operatör 2FA kurtarma | [operator-2fa-recovery.md](operator-2fa-recovery.md) |
| Genel durdurma | [global-stop.md](global-stop.md) |
| Hesap kısıtlaması ve sohbet dışa aktarma | [account-restriction.md](account-restriction.md) |
| Telefon kanalını resmî API'ye taşıma | [official-api-migration.md](official-api-migration.md) |
| Silme talebi | [erasure-request.md](erasure-request.md) (spec §10.4; not a §12.8 item) |

| Drill (plan 14) | Runbook | Evidence |
|---|---|---|
| Power loss (spec §12.7, B6) | [power-loss-drill.md](power-loss-drill.md) | `docs/v2/drills/<date>-power-loss.md` |
| Clean machine (spec §10.2), quarterly | [clean-machine-drill.md](clean-machine-drill.md) | `docs/v2/drills/<date>-clean-machine.md` |
| 72-hour soak (spec B7, §15.2) | [soak-test.md](soak-test.md) | `docs/v2/drills/<date>-soak.md` |
| Alert review | [alert-tuning.md](alert-tuning.md) | `docs/v2/drills/<date>-alert-review.md` |
| Phone hardware checks | [phone-recovery.md](phone-recovery.md) §5 | `docs/v2/drills/<date>-hardware-checks.md` |
| Key rotation | [secret-key-rotation.md](secret-key-rotation.md) | `docs/v2/drills/<date>-key-rotation.md` |

Also: [console-access.md](console-access.md) (the tunnel and Cloudflare Access).
```

`v2/docs/runbooks/incident-response.md` (plan 10) — in the table of §2, replace the row

```markdown
| `phone.*`, `monitor.device-lost`, `monitor.device-unauthorized` | the phone | `docs/runbooks/phone-setup.md`; never approve a USB debugging dialog for another computer |
```

with:

```markdown
| `phone.*`, `monitor.device-lost`, `monitor.device-unauthorized` | the phone | `docs/runbooks/phone-recovery.md`: what the ladder already tried (`recovery.*` on the ring) and what is yours (§4); set-up in `phone-setup.md`; never approve a USB debugging dialog for another computer |
```

- [ ] **Step 4: Run it and see it pass**

Run from `v2/`: `pnpm --filter @jeeta/ops test && pnpm lint`
Expected: every suite passes — `runbook-set.spec.ts` with one case for the index, one for the erasure runbook, one for
the mailbox runbook's Microsoft 365 warning and two per runbook file in `v2/docs/runbooks/` (every one of them, of every
plan), plan 10's `runbooks.spec.ts` unchanged;
`pnpm lint` exit 0.

- [ ] **Step 5: Commit**

```bash
cd .. && git add v2/docs/runbooks/phone-recovery.md v2/docs/runbooks/mailbox-connect.md v2/docs/runbooks/app-update-window.md \
  v2/docs/runbooks/account-restriction.md v2/docs/runbooks/official-api-migration.md v2/docs/runbooks/erasure-request.md \
  v2/docs/runbooks/README.md v2/docs/runbooks/incident-response.md \
  v2/deploy/ops/test/unit/runbook-set.spec.ts \
  && git commit -m "docs(v2-docs): complete the runbook set of spec 12.8 with its index" && cd v2
```

### Task 21: Contingency — the charge guard follows the recorded minimum level

**Condition: only when Task 1's gate printed `TASK 21 CHARGE_CAP_GUARD_PCT becomes <n>` (the recorded `D-CAP-MIN-LEVEL`
is a number below 78).** Otherwise skip to Task 22: the guard stays 78 (D282).

**Files:**
- Modify: `v2/services/phone/src/domain/device/charging.ts` (plan 05), `docs/v2/contracts.md` (C14-11)
- Test: `v2/services/phone/test/setup/plan14-charge-guard.spec.ts`

**Interfaces:**
- Consumes: `CHARGE_CAP_GUARD_PCT` (plan 05 C6, D282); the gate `node tools/experiments-gate/check-hardening-experiments.mjs` and its `BRANCH D-CAP-MIN-LEVEL <value>` line (Task 1, over plan 12's `decisions.mjs` — D337: no second reader); C14-11 as merged in `docs/v2/contracts.md`, marked **Conditional** (D335) in D282's row and after the §6.5(f) table.
- Produces: `CHARGE_CAP_GUARD_PCT` = the recorded minimum minus 2 (C14-11), applied and unmarked in `docs/v2/contracts.md`.

Why: the phone sat at that level while plugged in at its charge limit; with the guard above it, `monitor.not-charging`
would page all day on a phone that is fine (spec §12.2 "şarj sınırı %80").

- [ ] **Step 1: Write the failing test**

`v2/services/phone/test/setup/plan14-charge-guard.spec.ts`:

```ts
// v2/services/phone/test/setup/plan14-charge-guard.spec.ts — plan 14 Task 21 (only when D-CAP-MIN-LEVEL < 78): the guard
// of D282 sits 2 points under the lowest level the phone held plugged in at its charge limit (C14-11).
import { spawnSync } from 'node:child_process';
import { join } from 'node:path';
import { CHARGE_CAP_GUARD_PCT } from '../../src/domain/device/charging';

const GATE = join(__dirname, '..', '..', '..', '..', 'tools', 'experiments-gate', 'check-hardening-experiments.mjs');
/** The recorded value exactly as Task 1's gate reads it (plan 12's decisions.mjs: the newest decision line, else the
 *  table cell; D337 — no second reader). */
function recorded(key: string): string {
  const out = spawnSync(process.execPath, [GATE], { encoding: 'utf8' }).stdout;
  return new RegExp(`^BRANCH ${key} (\\S+)$`, 'm').exec(out)?.[1] ?? '';
}

it('CHARGE_CAP_GUARD_PCT is the recorded D-CAP-MIN-LEVEL minus 2', () => {
  const min = Number(recorded('D-CAP-MIN-LEVEL'));
  expect(Number.isInteger(min) && min >= 1 && min < 78).toBe(true);
  expect(CHARGE_CAP_GUARD_PCT).toBe(min - 2);
});
```

- [ ] **Step 2: Run it and see it fail**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs test/setup/plan14-charge-guard.spec.ts`
Expected: FAIL — `expect(received).toBe(expected)`: received `78`, expected the printed `<n>`.

- [ ] **Step 3: Change the guard**

In `v2/services/phone/src/domain/device/charging.ts` replace `export const CHARGE_CAP_GUARD_PCT = 78;` with
`export const CHARGE_CAP_GUARD_PCT = <n>;` — `<n>` is the number the gate printed in `TASK 21 CHARGE_CAP_GUARD_PCT becomes <n>`.
In `docs/v2/contracts.md` apply C14-11 and remove its **Conditional** marker (D335): in D282's row and in §6.5(f)'s
`phone.charging:<dev>` row replace `battery.pct < 78` with `battery.pct < <n>`; in D282's row replace the sentence that
starts `**Conditional** (plan 14 C14-11, only under its Task 21,` and ends `minus 2 (D335).` with
`` Applied by plan 14 Task 21 (C14-11): the recorded `D-CAP-MIN-LEVEL` is <n + 2>, so `CHARGE_CAP_GUARD_PCT` = <n>. ``
(with the two numbers written out);
delete the paragraph after the §6.5(f) table that starts `**Conditional** (D335; plan 14 C14-11, D282`.

- [ ] **Step 4: Run it and see it pass**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs test/setup/plan14-charge-guard.spec.ts src/domain/device && pnpm exec tsc -b services/phone && pnpm contracts:check`
Expected: the guard test passes, plan 05's `device-state.spec.ts` (which uses the constant by name) passes; `tsc -b` silent;
`pnpm contracts:check` exit 0. From the repository root `grep -cF 'Applied by plan 14 Task 21 (C14-11)' docs/v2/contracts.md`
prints `1`, and `grep -cF '**Conditional** (D335; plan 14 C14-11' docs/v2/contracts.md` and
`grep -cF '**Conditional** (plan 14 C14-11' docs/v2/contracts.md` both print `0`.

- [ ] **Step 5: Commit**

```bash
cd .. && git add v2/services/phone/src/domain/device/charging.ts v2/services/phone/test/setup/plan14-charge-guard.spec.ts docs/v2/contracts.md \
  && git commit -m "feat(v2-phone): set the charge guard below the level this phone holds at its charge limit" && cd v2
```

### Task 22: Contingency — the ladder never reboots this phone

**Condition: only when Task 1's gate printed `TASK 22 …` (the recorded `D-ADB-AUTH-AFTER-REBOOT` is `lost` or
`no-boot`).** Otherwise skip to Task 23: the reboot rung stays enabled.

**Files:**
- Modify: `v2/deploy/env/phone.env.example`
- Test: `v2/services/phone/test/setup/plan14-reboot.spec.ts`

**Interfaces:**
- Consumes: `PhoneEnvSchema.PHONE_RECOVERY_REBOOT` (Task 4), `rungAvailable` (Task 3); the gate's `BRANCH D-ADB-AUTH-AFTER-REBOOT <value>` line (Task 1, over plan 12's `decisions.mjs` — D337).
- Produces: the template's `PHONE_RECOVERY_REBOOT=disabled`; on the machine the same line in `/etc/jeeta/phone/phone.env`.

Why: a reboot would leave this phone `unauthorized` — a state the ladder must hand to a human (spec §9.5) — so the
rung would turn a recoverable fault into a human one. `device-recover` then refuses `REBOOT_DEVICE` with
`PHONE_RECOVERY_UNAVAILABLE` / `REBOOT_DISABLED` for the ladder, the monitor and the operator alike.

- [ ] **Step 1: Write the failing test**

`v2/services/phone/test/setup/plan14-reboot.spec.ts`:

```ts
// v2/services/phone/test/setup/plan14-reboot.spec.ts — plan 14 Task 22 (only when D-ADB-AUTH-AFTER-REBOOT is `lost` or
// `no-boot`): the template switches the reboot rung off, and the ladder then never reboots (C14-2, C14-3).
import { spawnSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { rungAvailable } from '../../src/domain/recovery/ladder';
import { PhoneEnvSchema } from '../../src/composition/config';

const ROOT = join(__dirname, '..', '..', '..', '..', '..');
const GATE = join(ROOT, 'v2', 'tools', 'experiments-gate', 'check-hardening-experiments.mjs');
const template = readFileSync(join(ROOT, 'v2', 'deploy', 'env', 'phone.env.example'), 'utf8');
/** The recorded value exactly as Task 1's gate reads it (plan 12's decisions.mjs; D337 — no second reader). */
function recorded(key: string): string {
  const out = spawnSync(process.execPath, [GATE], { encoding: 'utf8' }).stdout;
  return new RegExp(`^BRANCH ${key} (\\S+)$`, 'm').exec(out)?.[1] ?? '';
}

it('a phone that loses its adb authorisation on a reboot is never rebooted by the ladder', () => {
  expect(['lost', 'no-boot']).toContain(recorded('D-ADB-AUTH-AFTER-REBOOT'));
  expect(template).toMatch(/^PHONE_RECOVERY_REBOOT=disabled$/m);
  const value = /^PHONE_RECOVERY_REBOOT=(.*)$/m.exec(template)?.[1];
  expect(PhoneEnvSchema.shape.PHONE_RECOVERY_REBOOT.parse(value)).toBe('disabled');
  expect(rungAvailable('REBOOT_DEVICE', { powerCycle: true, reauthorize: true, reboot: false })).toBe(false);
});
```

- [ ] **Step 2: Run it and see it fail**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs test/setup/plan14-reboot.spec.ts`
Expected: FAIL — `expect(received).toMatch(expected)`: the template still says `PHONE_RECOVERY_REBOOT=enabled`.

- [ ] **Step 3: Switch the rung off**

In `v2/deploy/env/phone.env.example` replace `PHONE_RECOVERY_REBOOT=enabled` with `PHONE_RECOVERY_REBOOT=disabled`.
On the machine (an owner step, recorded in Task 25): `sudoedit /etc/jeeta/phone/phone.env` → the same line;
`sudo systemctl restart jeeta-phone`; the `phone.device` ring shows `recovery.rebootEnabled: false`.

- [ ] **Step 4: Run it and see it pass**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs test/setup/plan14-reboot.spec.ts src/composition/config.spec.ts`
Expected: both pass.

- [ ] **Step 5: Commit**

```bash
cd .. && git add v2/deploy/env/phone.env.example v2/services/phone/test/setup/plan14-reboot.spec.ts \
  && git commit -m "feat(v2-phone): never reboot a phone that loses its adb authorisation on restart" && cd v2
```

### Task 23: Contingency — the 80 % charge limit does not hold on this phone

**Condition: only when Task 1's gate printed `TASK 23 …` (the recorded `D-CHARGE-CAP-HOLDS` is `no`).** Otherwise skip
to Task 24.

**Files:**
- Modify: `docs/v2/device-experiments.md` (the owner's decision line)

**Interfaces:**
- Consumes: plan 05's experiment `cap` and its decision table; `phone-setup.md`; `daily-check.md` §3.
- Produces: the owner's recorded decision; no code. This plan builds **no** timed power switch: the phone's only cable
  is also its adb link, so any switch on it (the hub port included) cuts the phone off — a "timed switch" means a second,
  power-only path, which is hardware outside v2.

- [ ] **Step 1: The owner decides**

Two branches (spec §12.2 "şarj sınırı %80", R5 battery swelling):

1. **Another phone model** (recommended): a model whose charge limit holds. Buy it, set it up (`phone-setup.md`), run
   plan 05's experiments on it (all of them: the drivers of plans 12–13 are proven per model), then run Task 1's gate
   again; every later step of this plan runs on the new phone.
2. **Keep this phone and accept the risk until it is replaced:** the battery stays at 100 %. Weekly, look at the phone
   (not swollen, not hot; `daily-check.md` §3 monthly look becomes weekly) and replace it at the first sign.

- [ ] **Step 2: Record it**

Append to the `cap` experiment's section of `docs/v2/device-experiments.md` one line:
`- Owner decision (plan 14 Task 23, <YYYY-MM-DD>): another-model` or `- Owner decision (plan 14 Task 23, <YYYY-MM-DD>): accept-until-replaced`.

- [ ] **Step 3: Commit**

```bash
cd .. && git add docs/v2/device-experiments.md && git commit -m "docs(v2-docs): record the owner's decision on the phone's charge limit" && cd v2
```

### Task 24: Contingency — the adb authorisation expires on this phone

**Condition: only when Task 1's gate printed `TASK 24 …` (the recorded `D-ADB-AUTH-72H` is `lost`).** Otherwise skip to
Task 25.

**Files:**
- Modify: `docs/v2/device-experiments.md` (the follow-up line)

**Interfaces:**
- Consumes: plan 05's `jeeta-phone doctor --fix` (item `adb-auth-persistent`: `adb_allowed_connection_time=0`, run only
  while the device is PAUSED, D185); the soak's adb tail (Task 16).
- Produces: a phone whose authorisation no longer expires, proven by the soak's 8-day tail in Task 25; no code.

- [ ] **Step 1: Fix the setting**

Telefon → **Duraklat**; then on the machine:

```bash
sudo -u jeeta-phone jeeta-phone doctor --fix
sudo -u jeeta-phone /opt/jeeta-phone/android-sdk/platform-tools/adb shell settings get global adb_allowed_connection_time
```

Expected: the doctor reports `adb-auth-persistent` fixed; the second command prints `0`. Put the device back to
automatic.

- [ ] **Step 2: Make the 8-day tail mandatory and record it**

In Task 25 the soak runs with its default tail (`--tail-hours 120`) and its evidence must show `adb tail … PASS`.
Append to the `cap` experiment's section of `docs/v2/device-experiments.md`:
`- Follow-up (plan 14 Task 24, <YYYY-MM-DD>): adb_allowed_connection_time set to 0 by doctor --fix; proof: the 8-day tail of docs/v2/drills/<YYYY-MM-DD>-soak.md`.

- [ ] **Step 3: Commit**

```bash
cd .. && git add docs/v2/device-experiments.md && git commit -m "docs(v2-docs): record the adb authorisation fix before the soak" && cd v2
```

### Task 25: The owner's operations on the real machine — hardware checks, rotation, drills, soak

**Files:**
- Create: `docs/v2/drills/<YYYY-MM-DD>-hardware-checks.md`, `…-key-rotation.md`, `…-power-loss.md`, `…-clean-machine.md`, `…-soak.md`, `…-alert-review.md` (the owner's evidence, C14-10)

**Interfaces:**
- Consumes: everything of Tasks 1–24 installed on the machine; the runbooks `phone-recovery.md`, `secret-key-rotation.md`, `power-loss-drill.md`, `clean-machine-drill.md`, `soak-test.md`, `alert-tuning.md`, `release-and-update.md`.
- Produces: the recorded evidence that spec §9.5 L3, §12.7, §10.2, B6, B7 and §15.2 hold on this machine and this phone.

These steps cannot run in CI: they need the machine, the phone, the hub, the power and the owner. Each has its pass
criteria in its runbook; a FAIL is fixed on this branch (a new commit with its own test) and the step repeated. Evidence
files hold ids, codes, counts and times only (spec §10.6).

- [ ] **Step 1: Install a release candidate of this branch**

Make a release of the branch's head with a pre-release suffix, `jeeta2-<next version>-rc.1` (`release-and-update.md` §1),
and install it (`release-and-update.md` §2): `sudo /opt/jeeta/bin/update.sh jeeta2-<next version>-rc.1`.
Expected: `promoted jeeta2-<next version>-rc.1`; every ring green; on the phone machine run
`sudo deploy/host/phone/install-phone-host.sh` from the release's checkout for the uhubctl step (Task 7).

- [ ] **Step 2: USB rungs and hardware checks**

`phone-recovery.md` §2 (the `usb locate` lines and the hub rule), then §5 checks X1–X6.
Expected: all six pass; record them in `docs/v2/drills/<YYYY-MM-DD>-hardware-checks.md`. If Task 22 applied, the
`phone.device` ring shows `recovery.rebootEnabled: false` and X5 is recorded as "not run: reboot disabled (Task 22)".

- [ ] **Step 3: Rotate every key ring once**

`secret-key-rotation.md` §1–§3 for `auth`, `mail`, `monitor`, `conversation`, `phone`, one after another.
Expected: each ends with every `… 0/<n> stale` line (auth, mail, monitor) or `rotated <svc>: …` (conversation, phone);
`--verify` exit 0; one `SECRETS_REWRAPPED` audit row each for auth, mail, monitor. Record in `…-key-rotation.md`.

- [ ] **Step 4: The power-loss drill**

`power-loss-drill.md` §1–§5.
Expected: `power-loss drill: PASS` measured from the noted power-on time; the dead-man alarm within 2 minutes of the
power cut and of the internet loss. Record in `…-power-loss.md`.

- [ ] **Step 5: The clean-machine drill**

`clean-machine-drill.md` §1–§5.
Expected: `verify-restore: OK`, the login with TOTP, the phone `ready` without a new authorisation prompt,
`probe: EMAIL-<depth> <run id> passed` (and the phone channels' probes in use). Record in `…-clean-machine.md`.

- [ ] **Step 6: The 72-hour soak, the alert review and the 8-day tail**

`soak-test.md` §1–§5 on the machine as it now runs (after Step 5's end of drill), then `alert-tuning.md` over the
soak's window.
Expected: `sudo jeeta-ops soak report` exits 0 with every criterion `ok`; on day 8 the header says `adb tail to <time>: PASS.`
(Task 24 makes this line mandatory; without the phone channels it says `NO_PHONE`). The alert review's `FIX_CHANNEL`
findings: none open. Record in `…-soak.md` and `…-alert-review.md`.

- [ ] **Step 7: Commit the evidence**

```bash
cd .. && git add docs/v2/drills/ && git commit -m "docs(v2-docs): record the hardware checks, key rotation, drills and soak of plan 14" && cd v2
```

### Task 26: Verification — every gate, the scope, and the pull request

**Files:**
- None created. This task runs every gate of the plan and opens the pull request.

**Interfaces:**
- Consumes: everything of Tasks 1–20, each contingency 21–24 whose condition held, and Task 25's evidence.
- Produces: a green branch `feat/v2-14-hardening` and its pull request.

- [ ] **Step 1: The experiment gate and the contingencies**

Run from `v2/`: `node tools/experiments-gate/check-hardening-experiments.mjs`
Expected: five `BRANCH …` lines, exit 0; for every `TASK <n>` line it prints, that task's commit is on the branch
(`git log --oneline main..HEAD` shows it).

- [ ] **Step 2: Clean install and the workspace gates**

Run from `v2/`:

```bash
pnpm install --frozen-lockfile && pnpm generate && pnpm check:catalog && pnpm contracts:check && pnpm build && pnpm typecheck && pnpm lint \
  && pnpm arch && pnpm arch:test
```

Expected: `Lockfile is up to date` (no package added); the catalog check, the generated contracts, the build, the
type-check and `eslint .` silent or OK; `✔ no dependency violations found` (the new phone, persistence-pg and ops files
keep the hexagonal rules); the architecture lane green.

- [ ] **Step 3: Unit lanes**

Run from `v2/`:

```bash
pnpm --filter @jeeta/phone test && pnpm --filter @jeeta/persistence-pg test && pnpm --filter @jeeta/ops test \
  && pnpm --filter @jeeta/auth test && pnpm --filter @jeeta/mail test && pnpm --filter @jeeta/monitor test && pnpm --filter @jeeta/console test
```

Expected: every run `0 failed` and no skipped test; among them `ladder.spec.ts` (11), `usb-control.adapter.spec.ts` (6),
`device-recover-l3.spec.ts` (6), `recovery-ladder.spec.ts` (7), the `usb locate` suites (7), `usb-hub.spec.ts` (2),
`plan14-gate.spec.ts` (4), `rewrap.spec.ts` (5), `hardening-adapters.spec.ts` (2), `rotate-key.use-case.spec.ts` (7),
the alert review (4), the soak (17), the power drill (3), `verify-restore` (2), `hardening-cli.spec.ts` (2),
`hardening-units.spec.ts` (2) and `runbook-set.spec.ts`.

- [ ] **Step 4: Contract and component lanes (Docker: PostgreSQL 16.15, NATS 2.15)**

Run from `v2/`:

```bash
pnpm --filter @jeeta/libs-contract-tests test:contract && pnpm --filter @jeeta/phone test:contract \
  && pnpm --filter @jeeta/auth test:contract && pnpm --filter @jeeta/mail test:contract && pnpm --filter @jeeta/monitor test:contract \
  && pnpm --filter @jeeta/ops test:ops
```

Expected: `0 failed` — `rewrap-sealed-columns.contract.spec.ts` (3), `recovery-ladder.component.spec.ts` (2), the three
`rewrap-secrets.component.spec.ts` (2, 1, 1), the earlier plans' suites unchanged, and plan 10's Docker lane with the
host install cycle.

- [ ] **Step 5: Emulator lane**

In CI (or locally as Task 8 Step 4): the `emulator` job of `.github/workflows/v2-ci.yml` is green on the branch.
Expected: plan 11's emulator suites and `phone:emulator-reboot` `Tests: 2 passed, 2 total`.

- [ ] **Step 6: Scope and hygiene checks**

Run from the repository root:

```bash
grep -rn "LADDER_NOT_BUILT" v2/ | wc -l
git status --short desktop/ backend/ frontend/ | wc -l
git log --format=%B main..HEAD | grep -ciE 'co-authored|generated with|claude|anthropic'
git diff --stat main..HEAD -- v2/pnpm-lock.yaml v2/pnpm-workspace.yaml | wc -l
ls docs/v2/drills/
```

Expected: `0` (the staging refusal is gone from code and console); `0` (v1 untouched); `0` (no AI trailer or marker in
any commit); `0` (no dependency change); the six evidence files of Task 25.

- [ ] **Step 7: Supervision is part of done**

On the machine running Task 25's release candidate, the owner checks once more: the `phone.device` ring carries the
`recovery.*` metrics and says `idle` with `recovery.activeRung: null`; `systemctl is-enabled jeeta-soak-sample.timer jeeta-power-drill.service` →
`enabled` twice; `sudo jeeta-ops secrets check` → `secrets OK`; the board is green.

- [ ] **Step 8: Deliberately not in this plan**

- Removing a key from a ring, ever (HMAC rows need every key, D40), and any scheduled automatic rotation (the operator
  rotates, `secret-key-rotation.md`).
- Changing an alarm threshold or debounce: the review proposes, a normal release changes the check catalog
  (`alert-tuning.md` §2).
- A timed power switch for a phone whose charge limit does not hold (Task 23: hardware outside v2).
- The official Meta API adapters (spec §10.3: only with the owner's written approval, as a separate plan;
  `official-api-migration.md`).
- The soak or the drills as CI jobs (they need the real machine for days); a second machine for the clean-machine drill
  (the owner's hardware).
- `RESTART_APP` run by the ladder itself (plan 11's dialog policy owns the ANR row, C14-3); recovery of the hub itself
  beyond reporting it unavailable.
- A probe started automatically after a boot (the monitor restores probe slots across restarts, plan 03; the power
  drill's probe is the operator's measurement).

- [ ] **Step 9: Push and open the pull request**

```bash
git push -u origin feat/v2-14-hardening
gh pr create --base main --head feat/v2-14-hardening --title "v2 hardening: recovery ladder, key rotation, drills, soak, runbooks (plan 14)" \
  --body "Plan 14 of the v2 roadmap: the L3 recovery ladder with the USB rungs and the reboot cap, key rotation with re-sealing, the alert review, the power-loss and clean-machine drills, the 72-hour soak with the 8-day adb tail, and the complete runbook set of spec 12.8. Evidence of the owner's runs: docs/v2/drills/. Contract additions C14-1 to C14-11 are in docs/v2/contracts.md."
```

Expected: the pull request opens with that title and body and nothing else (no AI marker); every required check green.
