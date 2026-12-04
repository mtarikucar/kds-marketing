# Phone Liveness and Device Experiments Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** The USB phone is supervised from the host: three sandboxed systemd units run as user `jeeta-phone` (adb server, Appium, the `phone` service), and the `phone` service reports every second — on its NATS heartbeat and on `127.0.0.1:4130/health/ready` — whether the adb server, Appium and the phone are alive (device state from `host:track-devices`, adb round trip, battery, thermal status, connectivity, the Meta risk gate), with `jeeta-phone doctor [--fix]`, the phone set-up runbook, and device experiments 1–6 and 9 plus the 72-hour charge-limit check of spec §12.2, whose sanitised results in `docs/v2/device-experiments.md` decide the branches of plans 11–14.

**Architecture:** `v2/services/phone` is hexagonal: pure `domain/` (dump parsers, adb host protocol, device-state derivation, doctor checks, heartbeat evaluators), `application/` (`DeviceMonitor`, three use cases, ports), adapters (the adb CLI through raw `exec-out` argv with success markers, lifted from v1 `desktop/src/adb.ts`; the adb host protocol over TCP for `host:version`, `host:devices` and `host:track-devices`; `systemctl`/`ss`; Appium `/status`; the NATS KV risk gate; Postgres through Prisma 7 raw SQL), and one composition root that wires `@jeeta/platform`'s health registry, heartbeat, watchdog and systemd notifier. Product code holds no UI automation. The experiments are a separate, never-shipped workspace package `v2/experiments/phone`.

**Tech Stack:** Node 24.21.0, pnpm 12.8.1, TypeScript 6.0.3 (strict, `module node20`), zod 4.6.5, NestJS 11.2.7 (edge only), Prisma 7.10.0 + `@prisma/adapter-pg` 7.10.0, pg 8.23.1, PostgreSQL 16.15, NATS 2.15 through `@jeeta/bus-nats` (`@nats-io/*` 3.4.0), Jest 30.5.2 + `@swc/jest` 0.2.39; Android platform-tools 37.0.1, Appium 3.8.0 + `appium-uiautomator2-driver` 8.7.0, webdriverio 9.32.0 (experiments only); systemd, polkit, udev, nftables; GitHub Actions `reactivecircus/android-emulator-runner` v2.38.0.

**Spec:** `docs/superpowers/specs/2026-10-02-jeeta-v2-architecture-design.md` (sections §5.3, §6.1, §6.4, §7.5 — "adb çağrıları", risk gate, "Kalp atışı alanları", "Cihazda doğrulanacaklar" —, §9.1, §9.3, §9.5 L0, §10.3, §10.5, §10.6, §11.3, §12.1, §12.2, §12.3, §12.8, §13.1, §13.2, §15.2, B2, Ek A) and
`docs/v2/contracts.md` (§3, §5.5, §5.8, §6.5 device part, §8.11, §9, §11)

**Depends on:** `2026-10-02-jeeta-v2-01a-foundation-workspace-libs.md`, `2026-10-02-jeeta-v2-01b-foundation-bus-persistence-infra.md`, `2026-10-02-jeeta-v2-01c-foundation-arch-testkit-ci.md`, `2026-10-02-jeeta-v2-03-monitor-service.md`; and `2026-10-02-jeeta-v2-04-gateway-console.md` for experiments 2–6 (the console's Meta risk acceptance).

**Parts:** this plan is split in two files with this same header (PLAN-RULES 18): this file holds the header sections and Tasks 1–14; `2026-10-02-jeeta-v2-05-phone-liveness-device-experiments-part-2.md` holds Tasks 15–29.

## Global Constraints

- Every device call is `adb -L tcp:127.0.0.1:<port> -s <serial> exec-out <argv…>` with a raw argv array, never `adb shell`; the first argument is a command word (`^[a-z][a-z0-9_.-]*$`); a call succeeds only when its success marker is in stdout; the exit code is never read (spec §7.5 "adb çağrıları", contracts §6.5(e)).
- The adb server is `adb -L tcp:localhost:5037 server nodaemon` as `jeeta-phone`, never `-a` (spec §10.5); Appium listens on `127.0.0.1:4723`; the phone service's health endpoint is `127.0.0.1:4130` (spec §5.3, contracts §9.1).
- Units `jeeta-adb`, `jeeta-appium`, `jeeta-phone`: `User=jeeta-phone`, `Restart=always`, `RestartSec=2`, `StartLimitIntervalSec=0`, `ProtectSystem=strict`, `ProtectHome=yes`, `PrivateTmp=yes`, `NoNewPrivileges=yes`; `jeeta-phone` is `Type=notify`, `WatchdogSec=30`, `TimeoutStopSec=65` (spec §12.1, contracts §6.5(i)).
- Heartbeat every `HEARTBEAT_INTERVAL_MS` (1 s) on `v2.sys.hb.phone`; checks owned here: `phone.db`, `phone.bus`, `phone.outbox`, `phone.clock-step` (standard), `phone.control`, `phone.adb-server`, `phone.appium-server`, `phone.device:<dev>`, `phone.battery:<dev>`, `phone.charging:<dev>`, `phone.device-settings:<dev>`, `phone.retention` (contracts §6.5(f), §8.11).
- `phone.device:<dev>` is `down` on the single sample that sees `absent`, `unauthorized` or `offline`; the board is red within 3 s at the monitor and 6 s at the console (spec §9.3, B2).
- `phone.adb-server` / `phone.appium-server` are `down` after 3 consecutive failed seconds (contracts §6.5(f)).
- Battery and charging metrics: `battery.pct`, `battery.charging`, `battery.tempC`, `battery.thermalStatus`, `battery.plugged`, `notChargingForMs`; graded by the monitor (P2 `notChargingForMs > 300000`; P1 pct ≤ 30, tempC ≥ 40, thermal ≥ `severe`; spec §12.3).
- Risk gate: KV `v2-control` key `metaRiskAccepted`, read every 5 s, fail-closed (never read = closed; no successful read for `RISK_GATE_STALE_MS` = 60 s = closed, contracts §5.5 "unreadable means closed"); experiments 2–6 refuse to start until it is `ACCEPTED` (spec §7.5, §10.3).
- Operator attestations are asked again after `PHONE_LIMITS.attestationMaxAgeMs` = 90 days (spec §12.3).
- Pinned host versions: Node 24.21.0, platform-tools 37.0.1, Appium 3.8.0, `appium-uiautomator2-driver` 8.7.0; workspace versions only from the catalog (`catalog:`), never `latest` or a caret (PLAN-RULES 14).
- No UI automation in product code: no `uiautomator dump`, no `input` command, no WebdriverIO under `v2/services/phone/src` in this plan; WebdriverIO lives only in `v2/experiments/phone` (brief 05).
- The baseline migration `20261002000000_baseline/{migration.sql,down.sql}` is idempotent both ways and its up → down → up round trip leaves an identical catalog (CLAUDE.md, contracts §11.2).
- The repository is public: no phone number, username, message text, screenshot or UI dump in code, tests, fixtures, logs or `docs/v2/device-experiments.md`; experiment identities are typed per run into the terminal (spec §10.6).
- Branch `feat/v2-05-phone-liveness-device-experiments`; commits `feat(v2-phone): …` with no AI/Claude trailer or marker.

## Review Focus

1. **Shell metacharacters in an adb argument run on the phone instead of arriving as data** — pinned by Task 8 `adb-cli.adapter.spec.ts` ("refuses a first argument that is not a command word, a NUL, and a mutating call without a guard — without spawning") and Task 18 `adb.emulator.spec.ts` ("a text with shell metacharacters … reaches the device byte-identical", "a first argument that is not a command word never reaches the device shell").
2. **A pulled, unauthorized or offline phone still looks green** — pinned by Task 4 `device-state.spec.ts`, Task 5 `phone-evaluators.spec.ts` ("phone.device is down at once for absent, unauthorized and offline, unknown without the tracker"), Task 12 `device-monitor.spec.ts` ("an unplugged phone is absent at once") and Task 15 `phone-liveness.component.spec.ts` ("a pulled USB cable is red on the very next evaluation").
3. **A dead adb server is hidden, or a rival adb server is started beside `jeeta-adb`** — pinned by Task 5 (`down` after 3 failures), Task 8 `adb-socket.spec.ts` ("a closed port is SERVER_UNREACHABLE, never a started server"), Task 15 ("a dead adb server is red after three failed seconds") and Task 18 ("never starts a rival server").
4. **A Meta app is touched before the owner's risk acceptance** — pinned by Task 4 `risk-gate.spec.ts` (fail-closed parser), Task 10 `risk-gate.kv-adapter.spec.ts` ("closed until read; opens on a valid value; a lost bus keeps the last value for 60 s, then closes"), Task 12 `device-monitor.spec.ts` ("every call it makes is a read-only exec-out without a lease guard") and Task 22 `gate.spec.ts` ("open only when phone.control says ACCEPTED").
5. **Customer data leaks into the public repository through experiment captures or results** — pinned by Task 22 `sanitize.spec.ts` ("keeps only records of the exact package that carry our token; every other value becomes its shape"), Task 26 `results-file.spec.ts` ("holds nothing personal") and Task 21 `runbook.spec.ts` ("holds no phone number, e-mail address or secret value").

---

## Contract additions

Each block below is written in the form of `docs/v2/contracts.md` and names the place it goes. Task 1 inserts them
verbatim. None changes a `ts` block whose first line names a file under `v2/libs/contracts/src/`, so the extracted
`@jeeta/contracts` package and its parity check (plan 01a) are unaffected.

**C1 — §6.5(e), new bullet after "adb calling rules":**

- **adb client socket and the first argument** (plan 05; spec §7.5, §10.5): `AdbCliAdapter` takes the port from
  `PHONE_ADB_SERVER_SOCKET` (`tcp:localhost:<port>`) and passes `-L tcp:127.0.0.1:<port>` to the adb client. With a
  numeric host the client never starts a server of its own; with `localhost` it does (proven with platform-tools
  37.0.1: `cannot start server on remote host` vs. a new server), so a dead `jeeta-adb` is reported as
  `SERVER_UNREACHABLE` and never replaced by a rival server. A client of another version still kills the server,
  so every caller uses the pinned binary. adb wraps every `exec-out` argument after the first in single quotes for
  the device shell but passes the first unescaped (proven on Android 14): `args[0]` must match
  `^[a-z][a-z0-9_.-]*$`, no argument may contain NUL, otherwise `SPAWN_FAILED` without spawning.
  `READ_ONLY_ADB_COMMANDS` entries match word for word (`'pm list'` = `args[0] === 'pm' && args[1] === 'list'`).
  `serverVersion` and `listDevices` speak the adb host protocol over TCP (`host:version`, `host:devices`), not a
  process. The success markers this plan proves on the emulator live in `src/domain/device/markers.ts`:
  `dumpsys battery` → `Current Battery Service state:`; `dumpsys thermalservice` → `^Thermal Status: \d+$`;
  `dumpsys deviceidle` → `^\s*mScreenOn=(true|false)$`; `dumpsys window displays` → `^\s*mCurrentFocus=`;
  `dumpsys connectivity` → `^Active default network: (\d+|none)$`.

**C2 — §6.5(e), new file in the `application/ports/*.port.ts` block:**

```ts
// device-tracker.port.ts — `host:track-devices` on the adb server socket (spec §7.5 device state; §9.5 L0):
// reports the full list at connect and on every change; reconnects with back-off 1 s → 10 s.
import type { AdbDeviceEntry } from '@jeeta/contracts';
export interface DeviceTrackerListener {
  onDevices(devices: ReadonlyArray<AdbDeviceEntry>): void;
  onConnection(connected: boolean, error: string | null): void;
}
export interface DeviceTrackerPort {
  start(listener: DeviceTrackerListener): void;
  stop(): Promise<void>;
  connected(): boolean;
}
```

**C3 — §6.5(e), `DeviceRepository` gains one read (the active-device rule needs the tenant's rows):**

```ts
  list(tenantId: string): Promise<DeviceRecord[]>;                                         // oldest firstSeenAt first
```

**C4 — §6.5(e), new port files:**

```ts
// host-inspector.port.ts — the doctor's host-side reads, all unprivileged (doctor and service run as jeeta-phone)
export interface HostInspector {
  listeningTcp(): Promise<ReadonlyArray<{ address: string; port: number }> | null>;      // `ss -Hltn`; null when ss failed
  readText(path: string): Promise<string | null>;                                          // null when missing or unreadable
  unitActive(unit: string): Promise<boolean>;                                              // `systemctl is-active <unit>`
}
// doctor-attestation.repository.port.ts — operator attestations are audit_log rows DOCTOR_ATTESTED (§6.5(i))
import type { Attestation } from '../../domain/doctor/attestation';  // { check: AttestedCheckId; answer: 'yes' | 'no'; at: Date }
export interface DoctorAttestationRepository {
  /** The newest DOCTOR_ATTESTED row per check id. */
  latest(tenantId: string): Promise<ReadonlyMap<string, Attestation>>;
}
```

**C5 — §6.5(h), the device-state mapping and the active device (spec §7.5 "cihaz durumu"):** adb list state →
`DEVICE_STATES`: not listed → `absent` (`NOT_LISTED`); `unauthorized` → `unauthorized`; `no permissions` →
`unauthorized` (`NO_PERMISSIONS`); `offline`, `recovery`, `bootloader`, any other → `offline`; `device` → `ready`
when `getprop sys.boot_completed` is `1` and fewer than 3 consecutive round trips failed, else `online`
(`BOOTING`, `ROUND_TRIP_FAILING`). The supervised device is `PHONE_DEVICE_SERIAL` when set, else the oldest known
`devices` row, else the first listed serial; other serials are logged once and ignored.

**C6 — §6.5(f), `phone.charging:<dev>` metric rule:** `notChargingForMs` counts plugged-and-not-charging time only
while `battery.pct < 78` (`CHARGE_CAP_GUARD_PCT`): a Pixel holding its 80 % charge limit (spec §12.2) reports "not
charging" by design and must not page `monitor.not-charging`. It is 0 while charging, unplugged, or at/above the guard.

**C7 — §6.5(f), `phone.device-watch` sub-cadences:** one 1 s ticker: adb round trip (`getprop sys.boot_completed`)
and `dumpsys battery` every tick; `dumpsys deviceidle` (screen), `dumpsys thermalservice` and `dumpsys window
displays` (foreground package) every 5th tick; `dumpsys connectivity` every 30th; `systemctl show -p NRestarts`
of `jeeta-adb` and `jeeta-appium` every 10th. The screen state comes from `dumpsys deviceidle` `mScreenOn`
(`dumpsys power` is ~220 KB per call). Every call has a 900 ms timeout and no lease guard.

**C8 — §6.5(e) "Success markers", corrects the `dumpsys notification` row:** the marker is the header line
`Current Notification Manager state` (`NOTIFICATION_DUMP_MARKER`, `src/domain/notifications/markers.ts`), printed by
every dump. The list header is printed only while the device holds at least one notification, so it cannot tell
"no messages" from "unreadable". Experiment 1 confirms the literal on the real phone (`D-NOTIF-DUMP-MARKER`).

**C9 — §6.5(i) `DOCTOR_CHECKS` row `notifications-on`:** read with the **redacted** dump `dumpsys notification p
<package>` (never `--noredact`): only the `AppSettings: <pkg> (<uid>) importance=…` line is needed; `importance=NONE`
or no line = drift.

**C10 — §6.5(e) "Risk gate", amends D186:** `phone.settings-check` (the K2 `phone.device-settings` sampler, every
900 s, read-only `settings get` / `getprop` / `pm list` / `ime list` / redacted `dumpsys notification p`) also runs
while the gate is closed: it reads no Meta app's content and the spec's "yalnız cihazın canlılığını izler" covers
it as device supervision.

**C11 — §6.5(f) `phone.control` detail:** `ACCEPTED` | `NOT_ACCEPTED` (state `up`) | `NOT_READ` (state `unknown`) |
`READ_STALE` (state `unknown`: no successful read for `RISK_GATE_STALE_MS`, C18).
The experiments read it from `/health/ready` before touching a Meta app.

**C12 — §6.5(i) Appium layout (replaces the `/opt/jeeta-phone/appium/` row and `APPIUM_HOME` of
`jeeta-appium.service`):** Appium 3.8.0 is installed read-only (root, 0755) under `/opt/jeeta-phone/appium` with
`npm ci --omit=dev` from the committed `v2/deploy/host/phone/appium/package-lock.json`; `APPIUM_HOME` =
`/var/lib/jeeta-phone/state/appium` (the unit's `StateDirectory`), where `appium-uiautomator2-driver` 8.7.0 is
installed by user `jeeta-phone` — Appium 3.8.0 refuses to start with a read-only `APPIUM_HOME` (proven).

**C13 — §6.5(i), new unit `jeeta-phone-firewall.service` and the `firewall-rule` doctor row:** the nftables table
`inet jeeta_phone` is loaded by its own oneshot unit (`ExecStart=/usr/sbin/nft -f /etc/nftables.d/jeeta-phone.nft`,
`Before=jeeta-adb.service jeeta-appium.service`), never through `nftables.service` (the stock `/etc/nftables.conf`
begins with `flush ruleset`, which would also wipe Docker's rules). `firewall-rule` is read unprivileged:
`jeeta-phone-firewall.service` active and `/etc/nftables.d/jeeta-phone.nft` holding the shipped rule (`nft list
ruleset` needs root; the doctor runs as `jeeta-phone`). The rule also refuses root, so every manual adb call runs as
`sudo -u jeeta-phone`.

**C14 — §6.5(i) CLI:** `doctor [--fix] [--no-ask]`; `--fix` writes device settings only while the device's `mode`
is `PAUSED` (exit 2 otherwise), under a process-local `LeaseGuard` (`token = "cli:<pid>:1"`, aborted by SIGINT): the
CLI is a separate process and cannot hold the service's in-memory lease. Exit codes: 0 no drift, 1 drift, 2 no
device, an unreadable item or an unreachable database (then `--fix` is refused: the mode cannot be read). Ctrl-C at a
question skips the remaining questions and aborts the guard.

**C15 — §9.3 "Env template":** a line `#KEY=` declares an optional key that the template leaves unset (an empty
`KEY=` would fail validation); fitness rule 10 (`assertEnvParity`) counts it as present.

**C16 — §11 b.1 catalog and §3.9 single import sites:** catalog entry `webdriverio: 9.32.0`; `allowBuilds`
`edgedriver: false`, `geckodriver: false` (webdriverio's browser-driver downloaders; never needed against Appium);
workspace glob `experiments/*`. New §3.9 row: `webdriverio`, `node:child_process` — also
`experiments/phone/**` (throwaway device experiments of plan 05; never imported by a service, never built into an
image).

**C17 — §6.5(i) pinned host versions:** platform-tools **37.0.1** (`adb version` → `Version 37.0.1-…`), Appium
**3.8.0** (entry file `node_modules/appium/index.js`), `appium-uiautomator2-driver` **8.7.0**, Node **24.21.0**;
`install-phone-host.sh` verifies each after installing it.

**C18 — §6.5(e) "Risk gate" polling:** `KvRiskGate.poll()` reads the key with `bus.kvGet('v2-control',
'metaRiskAccepted')` every 5 s (`phone.control-poll`); a failed read keeps the last value and its age grows
(`controlReadAgeMs`). Once no read has succeeded for `RISK_GATE_STALE_MS` = 60 s (two missed 30 s re-assertions of
auth, `CONTROL_REASSERT_MS`), `accepted()` is `false` and `phone.control` is `unknown` `READ_STALE`: §5.5 "Absent /
unreadable means … the phone keeps its channels closed" wins over §3.3 `kvPoll`'s "a failed read keeps the last value".

**C19 — §6.5(b):** the phone's complete baseline (every table of §6.5(b) and the shared tables of §3.4.1) is created
by plan 05; plans 11–14 add migrations after it.

**C20 — §5.8 / §7, `v2.phone.q.accounts`:** owned by plan 11 (app accounts). Until then the gateway's SSE phone
part shows the device only and the accounts list is empty.

---

## File map

| File | Responsibility |
|---|---|
| `v2/services/phone/package.json`, `tsconfig.json`, `tsconfig.build.json` | the `@jeeta/phone` package |
| `v2/services/phone/jest.config.cjs`, `jest.contract.config.cjs`, `jest.emulator.config.cjs` | unit, contract + component, emulator lanes |
| `v2/services/phone/src/composition/config.ts` | `PhoneEnvSchema` (contracts §6.5(a), verbatim) |
| `v2/deploy/env/phone.env.example` | the systemd `EnvironmentFile` template |
| `v2/services/phone/prisma/schema.prisma`, `v2/services/phone/prisma.config.ts` | Prisma 7 schema (§6.5(b) + §3.4.1) and CLI config |
| `v2/services/phone/prisma/migrations/20261002000000_baseline/{migration.sql,down.sql}`, `migration_lock.toml` | the reversible baseline |
| `v2/services/phone/src/domain/device/markers.ts` | success markers of the vitals reads |
| `v2/services/phone/src/domain/device/{battery,thermal,screen,foreground,connectivity}.ts` | dump parsers |
| `v2/services/phone/src/domain/notifications/markers.ts` | `NOTIFICATION_DUMP_MARKER` |
| `v2/services/phone/src/domain/device/adb-protocol.ts` | adb host protocol framing and the device list parser |
| `v2/services/phone/src/domain/device/device-state.ts` | `deriveDeviceState`, `chooseActiveSerial` |
| `v2/services/phone/src/domain/device/charging.ts` | `ChargingTracker` (`notChargingForMs`) |
| `v2/services/phone/src/domain/risk/risk-gate.ts` | `parseRiskAccepted` (fail-closed) |
| `v2/services/phone/src/domain/doctor/{doctor-checks,attestation}.ts` | `DOCTOR_CHECKS` as data, attestation status |
| `v2/services/phone/src/domain/health/phone-evaluators.ts` | the heartbeat check rules of this plan |
| `v2/services/phone/src/application/ports/*.port.ts` | `AdbPort` (re-export), device tracker, device repository, risk gate, host units, host inspector, attestations, Appium, log |
| `v2/services/phone/src/application/use-case-context.ts` | `UseCaseContext` |
| `v2/services/phone/src/application/device/device-monitor.ts` | device liveness: state, vitals, transitions |
| `v2/services/phone/src/application/use-cases/{list-devices,prune-retention,run-doctor}.use-case.ts` | `q.devices`, retention, doctor |
| `v2/services/phone/src/adapters/outbound/adb/process-runner.ts` | the one `spawn` site (argv, no shell, timeout, abort) |
| `v2/services/phone/src/adapters/outbound/adb/adb-socket.ts` | adb host protocol client over TCP |
| `v2/services/phone/src/adapters/outbound/adb/adb-cli.adapter.ts` | `AdbPort` — the v1 lift |
| `v2/services/phone/src/adapters/outbound/adb/adb-device-tracker.adapter.ts` | `DeviceTrackerPort` over `host:track-devices` |
| `v2/services/phone/src/adapters/outbound/host/{systemd-units.adapter,host-inspector.adapter,unit-restart-counts,prisma-status}.ts` | `systemctl`, `ss`, restart counts, `prisma migrate status` |
| `v2/services/phone/src/adapters/outbound/http/appium-status.adapter.ts` | Appium `GET /status` |
| `v2/services/phone/src/adapters/outbound/bus/risk-gate.kv-adapter.ts` | `RiskGatePort` over KV |
| `v2/services/phone/src/adapters/outbound/persistence/{prisma-client,device.repository.pg,doctor-attestation.repository.pg}.ts` | Postgres adapters |
| `v2/services/phone/src/adapters/inbound/bus/devices.handler.ts` | `v2.phone.q.devices` responder |
| `v2/services/phone/src/adapters/inbound/schedule/{device-watch,control-poll,retention}.ticker.ts` | the three tickers |
| `v2/services/phone/src/adapters/inbound/cli/doctor.command.ts` | doctor output and exit code |
| `v2/services/phone/src/composition/{checks,app.module,wiring,main,cli}.ts` | composition root, health checks, entry points |
| `v2/services/phone/test/fakes/*.fake.ts` | in-memory fakes of this plan's ports |
| `v2/services/phone/test/contracts/*.contract.ts`, `*.memory.spec.ts`, `*.pg.contract.spec.ts`, `phone-bus.nats.contract.spec.ts` | port contract suites, NATS permissions |
| `v2/services/phone/test/support/{fake-adb-server,wait-for,phone-test-app}.ts` | test support |
| `v2/services/phone/test/component/phone-liveness.component.spec.ts` | the plan's end-to-end proof |
| `v2/services/phone/test/emulator/adb.emulator.spec.ts` | the adapter on a real Android emulator |
| `v2/services/phone/test/migrations/baseline-checks.spec.ts`, `test/deploy/{host-files,install-scripts,runbook}.spec.ts` | migration, deploy and runbook checks |
| `v2/tools/arch/phone-adb-calls.arch.spec.ts` | the phone's fitness rules |
| `.github/workflows/v2-ci.yml` (modify: plan 01c's workflow gains the job `emulator`) | the emulator lane (contracts D321) |
| `v2/deploy/systemd/{jeeta-adb,jeeta-appium,jeeta-phone,jeeta-phone-firewall}.service` | host units |
| `v2/deploy/host/{polkit/50-jeeta-phone.rules,udev/51-jeeta-phone.rules,nftables/jeeta-phone.nft,bin/jeeta-phone}` | host rules and CLI wrapper |
| `v2/deploy/host/phone/{install-phone-host.sh,uninstall-phone-host.sh,install-phone-release.sh,host-files.txt}` | host install, removal, release |
| `v2/deploy/host/phone/appium/{package.json,package-lock.json}` | pinned Appium |
| `v2/docs/runbooks/phone-setup.md` | the phone set-up runbook |
| `v2/experiments/phone/**` | throwaway experiments 1–6 and 9, the 72-hour charge-limit check `cap`, and their helpers |
| `docs/v2/device-experiments.md` | sanitised results and the decision table |
| `docs/v2/contracts.md` | the Contract additions above |
| `v2/pnpm-workspace.yaml`, `v2/tsconfig.json`, `v2/tsconfig.build.json`, `v2/tools/check-catalog.cjs` | workspace registration |

### Task 1: The `@jeeta/phone` package, its configuration and the contract additions

**Files:**
- Create: `v2/services/phone/package.json`, `v2/services/phone/tsconfig.json`, `v2/services/phone/tsconfig.build.json`
- Create: `v2/services/phone/jest.config.cjs`, `v2/services/phone/jest.contract.config.cjs`, `v2/services/phone/jest.emulator.config.cjs`
- Create: `v2/services/phone/src/composition/config.ts`, `v2/deploy/env/phone.env.example`
- Modify: `v2/tsconfig.json`, `v2/tsconfig.build.json`, `docs/v2/contracts.md`
- Test: `v2/services/phone/src/composition/config.spec.ts`

**Interfaces:**
- Consumes: `BaseEnvSchema`, `DatabaseEnvSchema` from plan 01b — `v2/libs/platform/src/index.ts` (contracts §3.5: zod objects whose `.shape` is spread; `BaseEnvSchema` holds `NODE_ENV`, `LOG_LEVEL`, `APP_VERSION`, `SERVICE_INSTANCE`, `TENANT_ID`, `HTTP_HOST`, `NATS_URL`, `NATS_NKEY_SEED_FILE`; `DatabaseEnvSchema` holds `DATABASE_URL_FILE`, `DB_POOL_MAX`); `v2/tsconfig.base.json` and `v2/jest.base.cjs` from plan 01a (Task 1 there; `jest.base.cjs` maps every `@jeeta/*` library to its `src/index.ts`).
- Produces: package `@jeeta/phone` with scripts `test`, `test:contract`, `test:emulator`, `prisma:generate`, `migrate:up`, `migrate:down`; `PhoneEnvSchema` (zod object) and `type PhoneEnv = z.output<typeof PhoneEnvSchema>` in `v2/services/phone/src/composition/config.ts`.

- [ ] **Step 0: Branch**

Run from the repository root (plans 01a, 01b, 01c and 03 are merged into `main`):

```bash
git switch main && git pull --ff-only && git switch -c feat/v2-05-phone-liveness-device-experiments
```

Expected: `Switched to a new branch 'feat/v2-05-phone-liveness-device-experiments'`.

- [ ] **Step 1: Create the package shell and write the failing test**

`prisma` is a runtime dependency here (not a dev dependency as in `hello`): the phone runs on the host, and its
release directory must be able to run `jeeta-phone migrate up|status` itself (contracts §6.5(i) "Updates").

`v2/services/phone/package.json`:

```json
{
  "name": "@jeeta/phone",
  "version": "0.0.0",
  "private": true,
  "main": "./dist/composition/main.js",
  "files": ["dist", "prisma", "prisma.config.ts"],
  "scripts": {
    "start": "node dist/composition/main.js",
    "test": "jest --config jest.config.cjs",
    "test:contract": "jest --config jest.contract.config.cjs --runInBand",
    "test:emulator": "jest --config jest.emulator.config.cjs --runInBand",
    "prisma:generate": "prisma generate --config prisma.config.ts",
    "migrate:up": "prisma migrate deploy --config prisma.config.ts",
    "migrate:down": "jeeta-migrate-down --migrations prisma/migrations --url-env DATABASE_URL"
  },
  "dependencies": {
    "@jeeta/bus": "workspace:*",
    "@jeeta/bus-nats": "workspace:*",
    "@jeeta/contracts": "workspace:*",
    "@jeeta/kernel": "workspace:*",
    "@jeeta/persistence": "workspace:*",
    "@jeeta/persistence-pg": "workspace:*",
    "@jeeta/platform": "workspace:*",
    "@nestjs/common": "catalog:",
    "@nestjs/core": "catalog:",
    "@nestjs/platform-express": "catalog:",
    "@prisma/adapter-pg": "catalog:",
    "@prisma/client": "catalog:",
    "pg": "catalog:",
    "prisma": "catalog:",
    "reflect-metadata": "catalog:",
    "rxjs": "catalog:",
    "zod": "catalog:"
  },
  "devDependencies": {
    "@jeeta/test-kit": "workspace:*",
    "@types/pg": "catalog:"
  }
}
```

`v2/services/phone/tsconfig.json`:

```json
{
  "extends": "../../tsconfig.base.json",
  "compilerOptions": {
    "noEmit": true,
    "tsBuildInfoFile": "../../.tsbuild/phone.tsbuildinfo",
    "types": ["node", "jest"],
    "experimentalDecorators": true,
    "emitDecoratorMetadata": true
  },
  "include": ["src/**/*.ts", "test/**/*.ts", "prisma.config.ts"],
  "references": [
    { "path": "../../libs/kernel/tsconfig.build.json" },
    { "path": "../../libs/contracts/tsconfig.build.json" },
    { "path": "../../libs/bus/tsconfig.build.json" },
    { "path": "../../libs/bus-nats/tsconfig.build.json" },
    { "path": "../../libs/persistence/tsconfig.build.json" },
    { "path": "../../libs/persistence-pg/tsconfig.build.json" },
    { "path": "../../libs/platform/tsconfig.build.json" },
    { "path": "../../libs/test-kit/tsconfig.build.json" }
  ]
}
```

`v2/services/phone/tsconfig.build.json`:

```json
{
  "extends": "../../tsconfig.base.json",
  "compilerOptions": {
    "rootDir": "src",
    "outDir": "dist",
    "tsBuildInfoFile": "dist/.tsbuildinfo",
    "types": ["node"],
    "experimentalDecorators": true,
    "emitDecoratorMetadata": true
  },
  "include": ["src/**/*.ts"],
  "exclude": ["src/**/*.spec.ts"],
  "references": [
    { "path": "../../libs/kernel/tsconfig.build.json" },
    { "path": "../../libs/contracts/tsconfig.build.json" },
    { "path": "../../libs/bus/tsconfig.build.json" },
    { "path": "../../libs/bus-nats/tsconfig.build.json" },
    { "path": "../../libs/persistence/tsconfig.build.json" },
    { "path": "../../libs/persistence-pg/tsconfig.build.json" },
    { "path": "../../libs/platform/tsconfig.build.json" }
  ]
}
```

`v2/services/phone/jest.config.cjs`:

```js
/** Unit layer (domain + application + in-memory adapters + file scans + local fake servers): no Docker, no device. */
/** @type {import('jest').Config} */
module.exports = {
  ...require('../../jest.base.cjs'),
  displayName: 'phone:unit',
  rootDir: __dirname,
  testMatch: ['<rootDir>/src/**/*.spec.ts', '<rootDir>/test/**/*.spec.ts'],
  testPathIgnorePatterns: ['/node_modules/', '\\.contract\\.spec\\.ts$', '\\.component\\.spec\\.ts$', '\\.emulator\\.spec\\.ts$'],
};
```

`v2/services/phone/jest.contract.config.cjs`:

```js
/** Contract + component layer: real PostgreSQL and NATS in Docker. Fails (never skips) when Docker is missing. */
/** @type {import('jest').Config} */
module.exports = {
  ...require('../../jest.base.cjs'),
  displayName: 'phone:contract',
  rootDir: __dirname,
  testMatch: ['<rootDir>/test/**/*.contract.spec.ts', '<rootDir>/test/**/*.component.spec.ts'],
  testTimeout: 60_000,
};
```

`v2/services/phone/jest.emulator.config.cjs`:

```js
/** Emulator lane: a booted Android emulator and the pinned adb (PHONE_TEST_ADB_BIN, PHONE_TEST_SERIAL,
 *  PHONE_TEST_ADB_PORT). Fails (never skips) when they are missing. */
/** @type {import('jest').Config} */
module.exports = {
  ...require('../../jest.base.cjs'),
  displayName: 'phone:emulator',
  rootDir: __dirname,
  testMatch: ['<rootDir>/test/emulator/**/*.emulator.spec.ts'],
  testTimeout: 60_000,
};
```

In `v2/tsconfig.json` add `{ "path": "services/phone" }` to `references`; in `v2/tsconfig.build.json` add
`{ "path": "services/phone/tsconfig.build.json" }`.

`v2/services/phone/src/composition/config.spec.ts`:

```ts
// v2/services/phone/src/composition/config.spec.ts
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { PhoneEnvSchema } from './config';

/** The KEY=value lines of deploy/env/phone.env.example ("#KEY=" lines are optional keys left unset). */
function exampleEnv(): Record<string, string> {
  const text = readFileSync(join(__dirname, '..', '..', '..', '..', 'deploy', 'env', 'phone.env.example'), 'utf8');
  const env: Record<string, string> = {};
  for (const line of text.split('\n')) {
    const m = /^([A-Z][A-Z0-9_]*)=(.*)$/.exec(line);
    if (m?.[1] !== undefined && m[2] !== undefined) env[m[1]] = m[2];
  }
  return env;
}

describe('PhoneEnvSchema (contracts §6.5(a))', () => {
  it('accepts the shipped env template and keeps the host-loopback defaults', () => {
    const c = PhoneEnvSchema.parse(exampleEnv());
    expect(c.HTTP_HOST).toBe('127.0.0.1');
    expect(c.HTTP_PORT).toBe(4130);
    expect(c.PHONE_ADB_SERVER_SOCKET).toBe('tcp:localhost:5037');
    expect(c.PHONE_DEVICE_SERIAL).toBeUndefined();
    expect(c.PHONE_NOTIF_DUMP_TIMEOUT_MS).toBeLessThan(1_000);
  });
  it('refuses an adb server socket that is not localhost (spec §10.5: never -a)', () => {
    expect(PhoneEnvSchema.safeParse({ ...exampleEnv(), PHONE_ADB_SERVER_SOCKET: 'tcp:0.0.0.0:5037' }).success).toBe(false);
    expect(PhoneEnvSchema.safeParse({ ...exampleEnv(), PHONE_ADB_SERVER_SOCKET: 'tcp:192.168.1.5:5037' }).success).toBe(false);
  });
  it('requires the key ring file (thread tombstone HMAC, spec §10.4)', () => {
    const env = exampleEnv();
    delete env['PHONE_SECRET_KEYS_FILE'];
    expect(PhoneEnvSchema.safeParse(env).success).toBe(false);
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run from `v2/`: `pnpm install && pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/composition/config.spec.ts`
Expected: FAIL with `Cannot find module './config' from 'src/composition/config.spec.ts'`.

- [ ] **Step 3: Implement**

`config.ts` is the `ts` block of contracts §6.5(a) whose first line is `// v2/services/phone/src/composition/config.ts`,
verbatim:

`v2/services/phone/src/composition/config.ts`:

```ts
// v2/services/phone/src/composition/config.ts
import { z } from 'zod';
import { BaseEnvSchema, DatabaseEnvSchema } from '@jeeta/platform';

/** Host process (systemd unit jeeta-phone, §6.5(i)). Spec-fixed numbers are constants (§6.5(h) PHONE_LIMITS),
 *  not env: only paths, endpoints and adapter timeouts are configurable. No PROBE_MARKER_KEY: the phone
 *  recognises probe tokens without the key (§4.6; spec §7.2 "yalnız monitor ile mail'e verilir"). */
export const PhoneEnvSchema = z.object({
  ...BaseEnvSchema.shape,
  ...DatabaseEnvSchema.shape,                                   // DATABASE_URL_FILE → postgresql://v2_phone:…@127.0.0.1:5440/v2_phone
  HTTP_HOST: z.string().min(1).default('127.0.0.1'),            // host loopback (spec §5.3); overrides BaseEnvSchema's 0.0.0.0
  HTTP_PORT: z.coerce.number().int().default(4130),
  /** Key ring "<kid>:<base64-32>[,…]" (parseKeyRing, §3.6) for the HMAC of thread_tombstones (spec §10.2, §10.4). */
  PHONE_SECRET_KEYS_FILE: z.string().min(1),
  /** Unset = the single attached device; set = only this serial is ever driven. */
  PHONE_DEVICE_SERIAL: z.string().min(1).optional(),
  PHONE_ADB_BIN: z.string().min(1).default('/opt/jeeta-phone/android-sdk/platform-tools/adb'),
  PHONE_ADB_SERVER_SOCKET: z.string().regex(/^tcp:localhost:\d+$/).default('tcp:localhost:5037'),  // spec §10.5: never -a
  PHONE_ADB_CALL_TIMEOUT_MS: z.coerce.number().int().min(500).max(30000).default(3000),
  PHONE_NOTIF_DUMP_TIMEOUT_MS: z.coerce.number().int().min(200).max(900).default(800),  // < the 1 s cadence (spec §9.1)
  PHONE_UI_DUMP_TIMEOUT_MS: z.coerce.number().int().min(1000).max(30000).default(10000),
  PHONE_APPIUM_URL: z.url().default('http://127.0.0.1:4723'),
  PHONE_APPIUM_SYSTEM_PORT: z.coerce.number().int().default(8200),   // uiautomator2 server port on the device side
  PHONE_UI_STEP_TIMEOUT_MS: z.coerce.number().int().min(1000).max(60000).default(15000),
  PHONE_EVIDENCE_DIR: z.string().min(1).default('/var/lib/jeeta-phone/evidence'),
  PHONE_SYSTEMCTL_BIN: z.string().min(1).default('/usr/bin/systemctl'),
  PHONE_SYSTEMD_NOTIFY_BIN: z.string().min(1).default('/usr/bin/systemd-notify'),
  /** Optional USB hub with per-port power switching (spec §12.2). Unset → rung USB_POWER_CYCLE is unavailable. */
  PHONE_USB_HUB_LOCATION: z.string().regex(/^[0-9-.]+$/).optional(),   // uhubctl -l
  PHONE_USB_HUB_PORT: z.coerce.number().int().min(1).max(32).optional(), // uhubctl -p
  PHONE_UHUBCTL_BIN: z.string().min(1).default('/usr/sbin/uhubctl'),
  /** sysfs path of the phone's USB device for re-authorisation (rung USB_REAUTHORIZE); set by `doctor --fix`. */
  PHONE_USB_SYSFS_DEVICE: z.string().regex(/^\/sys\/bus\/usb\/devices\/[0-9-.]+$/).optional(),
});
export type PhoneEnv = z.output<typeof PhoneEnvSchema>;
```

The env template. Optional keys are written `#KEY=` (Contract addition C15): an empty `KEY=` would fail the
schema's `min(1)`.

`v2/deploy/env/phone.env.example`:

```ini
# v2/deploy/env/phone.env.example → /etc/jeeta/phone/phone.env (root:jeeta-phone, 0640). Keys = PhoneEnvSchema
# (contracts §6.5(a)); fitness rule 10 compares the two. No secret values here: every secret is a *_FILE path.
# A line "#KEY=" declares an optional key that is left unset (an empty KEY= would fail validation).
NODE_ENV=production
LOG_LEVEL=info
APP_VERSION=0.0.0-dev
SERVICE_INSTANCE=phone-host
TENANT_ID=01900000-0000-7000-8000-000000000001
HTTP_HOST=127.0.0.1
HTTP_PORT=4130
NATS_URL=nats://127.0.0.1:4222
NATS_NKEY_SEED_FILE=/etc/jeeta/phone/secrets/nats.nkey
DATABASE_URL_FILE=/etc/jeeta/phone/secrets/database-url
DB_POOL_MAX=5
PHONE_SECRET_KEYS_FILE=/etc/jeeta/phone/secrets/secret-keys
# PHONE_DEVICE_SERIAL: unset = the single attached phone; set it to the serial `adb devices` prints to pin one phone.
#PHONE_DEVICE_SERIAL=
PHONE_ADB_BIN=/opt/jeeta-phone/android-sdk/platform-tools/adb
PHONE_ADB_SERVER_SOCKET=tcp:localhost:5037
PHONE_ADB_CALL_TIMEOUT_MS=3000
PHONE_NOTIF_DUMP_TIMEOUT_MS=800
PHONE_UI_DUMP_TIMEOUT_MS=10000
PHONE_APPIUM_URL=http://127.0.0.1:4723
PHONE_APPIUM_SYSTEM_PORT=8200
PHONE_UI_STEP_TIMEOUT_MS=15000
PHONE_EVIDENCE_DIR=/var/lib/jeeta-phone/evidence
PHONE_SYSTEMCTL_BIN=/usr/bin/systemctl
PHONE_SYSTEMD_NOTIFY_BIN=/usr/bin/systemd-notify
# PHONE_USB_HUB_LOCATION / PHONE_USB_HUB_PORT: uhubctl -l / -p of a power-switching hub (plan 14); unset = no power cycle.
#PHONE_USB_HUB_LOCATION=
#PHONE_USB_HUB_PORT=
PHONE_UHUBCTL_BIN=/usr/sbin/uhubctl
# PHONE_USB_SYSFS_DEVICE: /sys/bus/usb/devices/<port> of the phone, written by `doctor --fix` (plan 14); unset until then.
#PHONE_USB_SYSFS_DEVICE=
```

- [ ] **Step 4: Run it and see it pass**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/composition/config.spec.ts && pnpm exec tsc -b services/phone`
Expected: `Tests: 3 passed, 3 total`; `tsc -b` prints nothing and exits 0.

- [ ] **Step 5: Record the contract additions**

Insert each block of this plan's "Contract additions" section (C1–C20) into `docs/v2/contracts.md` at the place its
title names, verbatim, each followed by `(plan 05)` in its first line. Then, from `v2/`:

```bash
pnpm contracts:check
```

Expected: exit 0 — no `ts` block under `v2/libs/contracts/src/` changed (C1–C20 touch service files and prose only).

- [ ] **Step 6: Commit**

```bash
git add v2/services/phone/package.json v2/services/phone/tsconfig.json v2/services/phone/tsconfig.build.json \
  v2/services/phone/jest.config.cjs v2/services/phone/jest.contract.config.cjs v2/services/phone/jest.emulator.config.cjs \
  v2/services/phone/src/composition/config.ts v2/services/phone/src/composition/config.spec.ts \
  v2/deploy/env/phone.env.example v2/tsconfig.json v2/tsconfig.build.json v2/pnpm-lock.yaml docs/v2/contracts.md \
  && git commit -m "feat(v2-phone): add the phone package, its env schema and the plan 05 contract additions"
```

### Task 2: Prisma schema and the reversible baseline migration

**Files:**
- Create: `v2/services/phone/prisma/schema.prisma`, `v2/services/phone/prisma.config.ts`
- Create: `v2/services/phone/prisma/migrations/migration_lock.toml`
- Create: `v2/services/phone/prisma/migrations/20261002000000_baseline/migration.sql`, `…/down.sql`
- Create: `v2/services/phone/src/adapters/outbound/persistence/prisma-client.ts`
- Test: `v2/services/phone/test/migrations/baseline-checks.spec.ts`

**Interfaces:**
- Consumes: the `prisma` blocks of contracts §6.5(b) (heading `#### (b) Tables (\`v2_phone\`)`, first line `model Device {`) and §3.4.1 (heading `#### 3.4.1 Shared tables`, first line `model OutboxEvent {`); the raw-SQL part and the down of §6.5(b); the vocabularies `DEVICE_MODES`, `DEVICE_STATES`, `PHONE_CHANNELS`, `ACCOUNT_ROLES`, `PHONE_PACKAGES`, `PHONE_IDENTITY_KINDS`, `APP_ACCOUNT_MODES`, `APP_MODE_REASONS`, `APP_HALT_REASONS`, `THREAD_KEY_SOURCES`, `OBSERVATION_DIRECTIONS`, `OBSERVATION_KINDS`, `MEDIA_KINDS`, `OBSERVATION_SOURCES`, `OBSERVATION_STATES`, `OBSERVATION_LOG_REASONS`, `PHONE_SUPPRESSION_CODES`, `INTENT_KINDS`, `PROBE_DEPTHS`, `INTENT_STATES`, `SEND_FAILURE_CODES`, `SEND_UNCONFIRMED_CODES`, `JOURNAL_STEPS`, `LEASE_HOLDERS`, `JOURNAL_STEP_STATUSES`, `UI_BACKENDS`, `EVIDENCE_KINDS` from `@jeeta/contracts` (plan 01a); `jeeta-migrate-down` and `jeeta-migration-roundtrip` bins of `@jeeta/persistence-pg` (plan 01b, contracts §11 b.4).
- Produces: `createPrismaClient(connectionString: string, opts: { max: number; schema?: string }): PrismaClient` (contracts §9.2, D82) and `type PrismaClient` in `src/adapters/outbound/persistence/prisma-client.ts`; the generated client under `src/adapters/outbound/persistence/generated/` (never committed, `.gitignore` of plan 01a); the database objects of the phone baseline (383 catalog rows, below).

- [ ] **Step 1: Write the failing test**

`v2/services/phone/test/migrations/baseline-checks.spec.ts`:

```ts
// v2/services/phone/test/migrations/baseline-checks.spec.ts
import { existsSync, readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import {
  ACCOUNT_ROLES, APP_ACCOUNT_MODES, APP_HALT_REASONS, APP_MODE_REASONS, DEVICE_MODES, DEVICE_STATES, EVIDENCE_KINDS, INTENT_KINDS,
  INTENT_STATES, JOURNAL_STEP_STATUSES, JOURNAL_STEPS, LEASE_HOLDERS, MEDIA_KINDS, OBSERVATION_DIRECTIONS, OBSERVATION_KINDS,
  OBSERVATION_LOG_REASONS, OBSERVATION_SOURCES, OBSERVATION_STATES, PHONE_CHANNELS, PHONE_IDENTITY_KINDS, PHONE_PACKAGES,
  PHONE_SUPPRESSION_CODES, PROBE_DEPTHS, SEND_FAILURE_CODES, SEND_UNCONFIRMED_CODES, THREAD_KEY_SOURCES, UI_BACKENDS,
} from '@jeeta/contracts';

const MIGRATIONS = join(__dirname, '..', '..', 'prisma', 'migrations');
const BASELINE = join(MIGRATIONS, '20261002000000_baseline');
const up = readFileSync(join(BASELINE, 'migration.sql'), 'utf8');
const down = readFileSync(join(BASELINE, 'down.sql'), 'utf8');

/** contracts §6.5(b) "CHECK (enum columns, §6.0(b))": the column → vocabulary mapping, verbatim. */
const EXPECTED: Record<string, readonly string[]> = {
  devices_mode: DEVICE_MODES, devices_lastState: DEVICE_STATES,
  app_accounts_channel: PHONE_CHANNELS, app_accounts_role: ACCOUNT_ROLES, app_accounts_packageName: PHONE_PACKAGES,
  app_accounts_identityKind: PHONE_IDENTITY_KINDS, app_accounts_mode: APP_ACCOUNT_MODES, app_accounts_modeReason: APP_MODE_REASONS,
  app_accounts_haltReason: APP_HALT_REASONS,
  threads_keySource: THREAD_KEY_SOURCES, threads_identityKind: PHONE_IDENTITY_KINDS,
  observed_messages_direction: OBSERVATION_DIRECTIONS, observed_messages_kind: OBSERVATION_KINDS, observed_messages_mediaKind: MEDIA_KINDS,
  observed_messages_firstSource: OBSERVATION_SOURCES, observed_messages_state: OBSERVATION_STATES,
  observed_messages_logReason: OBSERVATION_LOG_REASONS, observed_messages_suppressionReason: PHONE_SUPPRESSION_CODES,
  intents_kind: INTENT_KINDS, intents_priority: ['REPLY', 'PROBE'], intents_probeDepth: PROBE_DEPTHS, intents_author: ['AI', 'OPERATOR', 'SYSTEM'],
  intents_recipientKind: PHONE_IDENTITY_KINDS, intents_state: INTENT_STATES, intents_outcomeCode: [...SEND_FAILURE_CODES, ...SEND_UNCONFIRMED_CODES],
  intents_lastStep: JOURNAL_STEPS,
  action_journal_leaseHolder: LEASE_HOLDERS, action_journal_step: JOURNAL_STEPS, action_journal_status: JOURNAL_STEP_STATUSES, action_journal_backend: UI_BACKENDS,
  evidence_kind: EVIDENCE_KINDS, validated_app_versions_packageName: PHONE_PACKAGES, validated_app_versions_side: ACCOUNT_ROLES,
};

describe('phone baseline migration (contracts §6.5(b), D2, D46)', () => {
  it('every migration directory holds both halves (spec §13.2 rule 7)', () => {
    for (const dir of readdirSync(MIGRATIONS, { withFileTypes: true }).filter((d) => d.isDirectory())) {
      expect(existsSync(join(MIGRATIONS, dir.name, 'migration.sql'))).toBe(true);
      expect(existsSync(join(MIGRATIONS, dir.name, 'down.sql'))).toBe(true);
    }
  });
  it('has one CHECK per enum column with exactly the contract vocabulary', () => {
    const found: Record<string, string[]> = {};
    for (const m of up.matchAll(/ADD CONSTRAINT "(\w+)_check" CHECK \("(\w+)" IN \(([^)]*)\)\)/g)) {
      found[m[1] ?? ''] = (m[3] ?? '').split(',').map((v) => v.trim().replace(/^'|'$/g, ''));
    }
    expect(Object.keys(found).sort()).toEqual(Object.keys(EXPECTED).sort());
    for (const [name, values] of Object.entries(EXPECTED)) expect(found[name]).toEqual([...values]);
  });
  it('the down drops every table the up creates, with IF EXISTS', () => {
    const created = [...up.matchAll(/CREATE TABLE IF NOT EXISTS "(\w+)"/g)].map((m) => m[1]);
    const dropped = [...down.matchAll(/DROP TABLE IF EXISTS "(\w+)"/g)].map((m) => m[1]);
    expect([...dropped].sort()).toEqual([...created].sort());
    expect(down).not.toMatch(/DROP TABLE "(?!.*IF EXISTS)/);
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs test/migrations`
Expected: FAIL with `ENOENT: no such file or directory, open` … `prisma/migrations/20261002000000_baseline/migration.sql`.

- [ ] **Step 3: Implement**

`schema.prisma` is the proven generator + datasource of contracts §11 b.6 followed, verbatim and in this order, by
the two `prisma` blocks named under Consumes. Write it with this script, run from `v2/` (it fails loudly if a
heading moved):

```bash
node - <<'EOF'
// Writes services/phone/prisma/schema.prisma = generator + datasource + contracts §6.5(b) models + §3.4.1 models.
const fs = require('node:fs');
const doc = fs.readFileSync('../docs/v2/contracts.md', 'utf8').split('\n');
function prismaBlockAfter(heading) {
  let i = doc.findIndex((l) => l.startsWith(heading));
  if (i < 0) throw new Error(`heading not found: ${heading}`);
  while (!doc[i].startsWith('```prisma')) i += 1;
  let j = i + 1;
  while (!doc[j].startsWith('```')) j += 1;
  return doc.slice(i + 1, j).join('\n');
}
const head = [
  'generator client {',
  '  provider               = "prisma-client"',
  '  output                 = "../src/adapters/outbound/persistence/generated"',
  '  moduleFormat           = "cjs"',
  '  runtime                = "nodejs"',
  '  generatedFileExtension = "ts"',
  '  importFileExtension    = ""',
  '}',
  '',
  'datasource db {',
  '  provider = "postgresql"',
  '}',
  '',
].join('\n');
// contracts §6.5(b): the `canaryCountedAt` line of `model Intent` belongs to plan 11's later migration
// 20261003110000_intent_canary_counted (D316), not to this baseline; plan 11 adds it back together with that migration.
const phoneLines = prismaBlockAfter('#### (b) Tables (`v2_phone`)').split('\n');
const later = (l) => /^\s+canaryCountedAt\s/.test(l);
if (phoneLines.filter(later).length > 1) throw new Error('contracts §6.5(b): more than one canaryCountedAt line');
const phone = phoneLines.filter((l) => !later(l)).join('\n');
const shared = prismaBlockAfter('#### 3.4.1 Shared tables');
fs.writeFileSync('services/phone/prisma/schema.prisma', `${head}\n${phone}\n\n${shared}\n`);
EOF
```

Check: `sha256sum services/phone/prisma/schema.prisma` prints
`da152613f990d5ab50d8b66c86886c7dbb36aa301942ea2ce9e64bc4eda0f82e` while those two blocks of contracts.md are
unchanged (D324 keys `validated_app_versions` by `@@unique([tenantId, packageName, side, versionName])`) (if a later contracts edit changed them, the hash differs and the parity check in Step 4 is the judge).

`v2/services/phone/prisma.config.ts`:

```ts
import { readFileSync } from 'node:fs';
import { defineConfig } from 'prisma/config';

// Prisma 7 does not load .env files. Both values are optional on purpose (contracts §11 e.9): without them
// `prisma generate` still runs. DATABASE_URL wins; otherwise the trimmed content of DATABASE_URL_FILE (§9.2, D81).
const fileUrl = process.env['DATABASE_URL_FILE'] ? readFileSync(process.env['DATABASE_URL_FILE'], 'utf8').trim() : undefined;
const url = process.env['DATABASE_URL'] ?? fileUrl;
const shadowDatabaseUrl = process.env['SHADOW_DATABASE_URL'];

export default defineConfig({
  schema: 'prisma/schema.prisma',
  migrations: { path: process.env['PRISMA_MIGRATIONS_PATH'] ?? 'prisma/migrations' },
  ...(url ? { datasource: { url, ...(shadowDatabaseUrl ? { shadowDatabaseUrl } : {}) } } : {}),
});
```

`v2/services/phone/prisma/migrations/migration_lock.toml`:

```toml
# Please do not edit this file manually
# It should be added in your version-control system (e.g., Git)
provider = "postgresql"
```

`migration.sql` is `prisma migrate diff --from-empty --to-schema prisma/schema.prisma --script` made idempotent
(`IF NOT EXISTS`; `DROP CONSTRAINT IF EXISTS` before every `ADD CONSTRAINT`), then the raw part of contracts §6.5(b)
(partial unique indexes, `CHECK`s, the `audit_log` trigger) and one `CHECK` per enum column of the §6.5(b) mapping:

`v2/services/phone/prisma/migrations/20261002000000_baseline/migration.sql`:

```sql
-- v2/services/phone/prisma/migrations/20261002000000_baseline/migration.sql
-- Baseline of v2_phone (contracts §6.5(b), D46). Idempotent where PostgreSQL allows it (IF NOT EXISTS; DROP … IF EXISTS before each ADD CONSTRAINT).

-- shared table outbox (@jeeta/persistence-pg) — contracts §3.4.1
CREATE TABLE IF NOT EXISTS "outbox" (
    "id" TEXT NOT NULL,
    "tenantId" TEXT NOT NULL,
    "type" TEXT NOT NULL,
    "version" INTEGER NOT NULL,
    "subject" TEXT NOT NULL,
    "envelope" JSONB NOT NULL,
    "idempotencyKey" TEXT NOT NULL,
    "correlationId" TEXT NOT NULL,
    "status" TEXT NOT NULL DEFAULT 'queued',
    "attempts" INTEGER NOT NULL DEFAULT 0,
    "lastError" TEXT,
    "nextAttemptAt" TIMESTAMPTZ(3) NOT NULL DEFAULT CURRENT_TIMESTAMP,
    "dispatchedAt" TIMESTAMPTZ(3),
    "streamSeq" BIGINT,
    "republishNo" INTEGER NOT NULL DEFAULT 0,
    "createdAt" TIMESTAMPTZ(3) NOT NULL DEFAULT CURRENT_TIMESTAMP,
    CONSTRAINT "outbox_pkey" PRIMARY KEY ("id"),
    CONSTRAINT "outbox_status_check" CHECK ("status" IN ('queued', 'dispatched'))
);
CREATE UNIQUE INDEX IF NOT EXISTS "outbox_tenantId_idempotencyKey_key" ON "outbox"("tenantId", "idempotencyKey");
CREATE INDEX IF NOT EXISTS "outbox_status_nextAttemptAt_idx" ON "outbox"("status", "nextAttemptAt");
CREATE INDEX IF NOT EXISTS "outbox_dispatchedAt_idx" ON "outbox"("dispatchedAt");

-- shared table consumed_events (@jeeta/persistence-pg) — contracts §3.4.1
CREATE TABLE IF NOT EXISTS "consumed_events" (
    "tenantId" TEXT NOT NULL,
    "consumer" TEXT NOT NULL,
    "eventId" TEXT NOT NULL,
    "eventType" TEXT NOT NULL,
    "consumedAt" TIMESTAMPTZ(3) NOT NULL DEFAULT CURRENT_TIMESTAMP,
    CONSTRAINT "consumed_events_pkey" PRIMARY KEY ("tenantId", "consumer", "eventId")
);
CREATE INDEX IF NOT EXISTS "consumed_events_tenantId_consumedAt_idx" ON "consumed_events"("tenantId", "consumedAt");

-- shared table processed_commands (@jeeta/persistence-pg) — contracts §3.4.1
CREATE TABLE IF NOT EXISTS "processed_commands" (
    "tenantId" TEXT NOT NULL,
    "subject" TEXT NOT NULL,
    "idempotencyKey" TEXT NOT NULL,
    "requestHash" TEXT NOT NULL,
    "response" JSONB NOT NULL,
    "createdAt" TIMESTAMPTZ(3) NOT NULL DEFAULT CURRENT_TIMESTAMP,
    CONSTRAINT "processed_commands_pkey" PRIMARY KEY ("tenantId", "subject", "idempotencyKey")
);
CREATE INDEX IF NOT EXISTS "processed_commands_tenantId_createdAt_idx" ON "processed_commands"("tenantId", "createdAt");

-- shared table jobs (@jeeta/persistence-pg) — contracts §3.4.1
CREATE TABLE IF NOT EXISTS "jobs" (
    "id" TEXT NOT NULL,
    "tenantId" TEXT NOT NULL,
    "kind" TEXT NOT NULL,
    "runAt" TIMESTAMPTZ(3) NOT NULL,
    "payload" JSONB NOT NULL,
    "dedupKey" TEXT,
    "status" TEXT NOT NULL DEFAULT 'PENDING',
    "attempts" INTEGER NOT NULL DEFAULT 0,
    "maxAttempts" INTEGER NOT NULL DEFAULT 5,
    "lastError" TEXT,
    "lockedAt" TIMESTAMPTZ(3),
    "lockedBy" TEXT,
    "completedAt" TIMESTAMPTZ(3),
    "correlationId" TEXT,
    "createdAt" TIMESTAMPTZ(3) NOT NULL DEFAULT CURRENT_TIMESTAMP,
    "updatedAt" TIMESTAMPTZ(3) NOT NULL,
    CONSTRAINT "jobs_pkey" PRIMARY KEY ("id"),
    CONSTRAINT "jobs_status_check" CHECK ("status" IN ('PENDING', 'RUNNING', 'DONE', 'FAILED', 'CANCELLED'))
);
CREATE INDEX IF NOT EXISTS "jobs_status_runAt_idx" ON "jobs"("status", "runAt");
CREATE INDEX IF NOT EXISTS "jobs_tenantId_kind_idx" ON "jobs"("tenantId", "kind");
CREATE INDEX IF NOT EXISTS "jobs_completedAt_idx" ON "jobs"("completedAt");
-- Rescheduling collapses onto the same PENDING row (raw: Prisma cannot express WHERE).
CREATE UNIQUE INDEX IF NOT EXISTS "jobs_pending_dedup" ON "jobs"("tenantId", "kind", "dedupKey")
    WHERE "status" = 'PENDING' AND "dedupKey" IS NOT NULL;

-- shared table audit_log (@jeeta/persistence-pg) — contracts §3.4.1
CREATE TABLE IF NOT EXISTS "audit_log" (
    "id" TEXT NOT NULL,
    "tenantId" TEXT NOT NULL,
    "at" TIMESTAMPTZ(3) NOT NULL,
    "actorKind" TEXT NOT NULL,
    "actorId" TEXT NOT NULL,
    "action" TEXT NOT NULL,
    "targetKind" TEXT NOT NULL,
    "targetId" TEXT,
    "correlationId" TEXT,
    "detail" JSONB,
    CONSTRAINT "audit_log_pkey" PRIMARY KEY ("id"),
    CONSTRAINT "audit_log_actorKind_check" CHECK ("actorKind" IN ('operator', 'service', 'system', 'probe'))
);
CREATE INDEX IF NOT EXISTS "audit_log_tenantId_at_idx" ON "audit_log"("tenantId", "at");
CREATE INDEX IF NOT EXISTS "audit_log_tenantId_targetKind_targetId_idx" ON "audit_log"("tenantId", "targetKind", "targetId");
-- Append-only (spec §10.1): no UPDATE; DELETE only by the retention job (AuditLog.prune, rows older than 3 years).
CREATE OR REPLACE FUNCTION "audit_log_no_update"() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN RAISE EXCEPTION 'audit_log is append-only'; END $$;
DROP TRIGGER IF EXISTS "audit_log_no_update" ON "audit_log";
CREATE TRIGGER "audit_log_no_update" BEFORE UPDATE ON "audit_log" FOR EACH ROW EXECUTE FUNCTION "audit_log_no_update"();

-- ── phone tables (DDL generated by Prisma 7.10.0 from schema.prisma, then IF NOT EXISTS / guarded constraints) ──

-- CreateTable
CREATE TABLE IF NOT EXISTS "devices" (
    "id" TEXT NOT NULL,
    "tenantId" TEXT NOT NULL,
    "serial" TEXT NOT NULL,
    "model" TEXT,
    "androidVersion" TEXT,
    "label" TEXT NOT NULL,
    "mode" TEXT NOT NULL DEFAULT 'PAUSED',
    "modeChangedAt" TIMESTAMPTZ(3),
    "modeChangedBy" TEXT,
    "lastState" TEXT NOT NULL DEFAULT 'absent',
    "lastStateAt" TIMESTAMPTZ(3),
    "firstSeenAt" TIMESTAMPTZ(3) NOT NULL,
    "createdAt" TIMESTAMPTZ(3) NOT NULL DEFAULT CURRENT_TIMESTAMP,
    "updatedAt" TIMESTAMPTZ(3) NOT NULL,

    CONSTRAINT "devices_pkey" PRIMARY KEY ("id")
);

-- CreateTable
CREATE TABLE IF NOT EXISTS "app_accounts" (
    "id" TEXT NOT NULL,
    "tenantId" TEXT NOT NULL,
    "deviceId" TEXT NOT NULL,
    "channel" TEXT NOT NULL,
    "role" TEXT NOT NULL,
    "packageName" TEXT NOT NULL,
    "androidUserId" INTEGER NOT NULL DEFAULT 0,
    "identityKind" TEXT NOT NULL,
    "identityValue" TEXT NOT NULL,
    "displayName" TEXT NOT NULL,
    "probeCounterpartId" TEXT,
    "mode" TEXT NOT NULL DEFAULT 'AUTO',
    "modeReason" TEXT NOT NULL DEFAULT 'OPERATOR',
    "modeChangedAt" TIMESTAMPTZ(3),
    "haltedAt" TIMESTAMPTZ(3),
    "haltReason" TEXT,
    "haltMinUntil" TIMESTAMPTZ(3),
    "haltEvidenceId" TEXT,
    "installed" BOOLEAN,
    "versionName" TEXT,
    "versionCode" BIGINT,
    "versionCheckedAt" TIMESTAMPTZ(3),
    "loggedIn" BOOLEAN,
    "loggedInCheckedAt" TIMESTAMPTZ(3),
    "muted" BOOLEAN,
    "lastTouchedAt" TIMESTAMPTZ(3),
    "lastInboundAt" TIMESTAMPTZ(3),
    "lastSendAt" TIMESTAMPTZ(3),
    "appAutomationTexts" TEXT[] DEFAULT ARRAY[]::TEXT[],
    "registeredAt" TIMESTAMPTZ(3) NOT NULL,
    "removedAt" TIMESTAMPTZ(3),
    "createdAt" TIMESTAMPTZ(3) NOT NULL DEFAULT CURRENT_TIMESTAMP,
    "updatedAt" TIMESTAMPTZ(3) NOT NULL,

    CONSTRAINT "app_accounts_pkey" PRIMARY KEY ("id")
);

-- CreateTable
CREATE TABLE IF NOT EXISTS "threads" (
    "id" TEXT NOT NULL,
    "tenantId" TEXT NOT NULL,
    "appAccountId" TEXT NOT NULL,
    "conversationKey" TEXT NOT NULL,
    "keySource" TEXT NOT NULL,
    "identityKind" TEXT,
    "identityValue" TEXT,
    "identityProvenAt" TIMESTAMPTZ(3),
    "recordedTitle" TEXT,
    "lastTitle" TEXT,
    "isGroup" BOOLEAN NOT NULL DEFAULT false,
    "isMessageRequest" BOOLEAN NOT NULL DEFAULT false,
    "messageRequestAcceptedAt" TIMESTAMPTZ(3),
    "muted" BOOLEAN NOT NULL DEFAULT false,
    "contactId" TEXT,
    "conversationId" TEXT,
    "watermarkObservationId" TEXT,
    "watermarkDay" TEXT,
    "watermarkMinute" TEXT,
    "watermarkOrdinal" INTEGER,
    "firstSyncedAt" TIMESTAMPTZ(3),
    "lastReadAt" TIMESTAMPTZ(3),
    "lastNotificationAt" TIMESTAMPTZ(3),
    "listPreviewHash" TEXT,
    "listTimeLabel" TEXT,
    "createdAt" TIMESTAMPTZ(3) NOT NULL DEFAULT CURRENT_TIMESTAMP,
    "updatedAt" TIMESTAMPTZ(3) NOT NULL,

    CONSTRAINT "threads_pkey" PRIMARY KEY ("id")
);

-- CreateTable
CREATE TABLE IF NOT EXISTS "thread_tombstones" (
    "id" TEXT NOT NULL,
    "tenantId" TEXT NOT NULL,
    "appAccountId" TEXT NOT NULL,
    "conversationKeyHmac" TEXT NOT NULL,
    "keyId" TEXT NOT NULL,
    "watermarkDay" TEXT,
    "watermarkMinute" TEXT,
    "watermarkOrdinal" INTEGER,
    "erasureId" TEXT NOT NULL,
    "createdAt" TIMESTAMPTZ(3) NOT NULL,

    CONSTRAINT "thread_tombstones_pkey" PRIMARY KEY ("id")
);

-- CreateTable
CREATE TABLE IF NOT EXISTS "observed_messages" (
    "id" TEXT NOT NULL,
    "tenantId" TEXT NOT NULL,
    "appAccountId" TEXT NOT NULL,
    "threadId" TEXT NOT NULL,
    "messageKey" TEXT NOT NULL,
    "direction" TEXT NOT NULL,
    "kind" TEXT NOT NULL,
    "mediaKind" TEXT,
    "text" TEXT NOT NULL,
    "textNorm" TEXT NOT NULL,
    "textTruncated" BOOLEAN NOT NULL DEFAULT false,
    "targetObservationId" TEXT,
    "senderLabel" TEXT,
    "notificationKey" TEXT,
    "notifPostedAt" TIMESTAMPTZ(3),
    "notifMessageAt" TIMESTAMPTZ(3),
    "screenDay" TEXT,
    "screenMinute" TEXT,
    "screenOrdinal" INTEGER,
    "firstSource" TEXT NOT NULL,
    "seenInNotificationAt" TIMESTAMPTZ(3),
    "seenInThreadAt" TIMESTAMPTZ(3),
    "state" TEXT NOT NULL,
    "logReason" TEXT,
    "automationAllowed" BOOLEAN,
    "suppressionReason" TEXT,
    "intentId" TEXT,
    "turnId" TEXT,
    "eventId" TEXT,
    "forwardedAt" TIMESTAMPTZ(3),
    "forwardAttempts" INTEGER NOT NULL DEFAULT 0,
    "nextRepublishAt" TIMESTAMPTZ(3),
    "ingestedAt" TIMESTAMPTZ(3),
    "probeRunId" TEXT,
    "probeToken" TEXT,
    "editedAt" TIMESTAMPTZ(3),
    "deletedAt" TIMESTAMPTZ(3),
    "correlationId" TEXT NOT NULL,
    "createdAt" TIMESTAMPTZ(3) NOT NULL,
    "lastSeenAt" TIMESTAMPTZ(3) NOT NULL,

    CONSTRAINT "observed_messages_pkey" PRIMARY KEY ("id")
);

-- CreateTable
CREATE TABLE IF NOT EXISTS "intents" (
    "id" TEXT NOT NULL,
    "tenantId" TEXT NOT NULL,
    "kind" TEXT NOT NULL,
    "priority" TEXT NOT NULL,
    "appAccountId" TEXT,
    "threadId" TEXT,
    "conversationId" TEXT,
    "turnId" TEXT,
    "attemptNo" INTEGER NOT NULL DEFAULT 1,
    "probeRunId" TEXT,
    "probeDepth" TEXT,
    "probeToken" TEXT,
    "probeTokenConsumedAt" TIMESTAMPTZ(3),
    "author" TEXT,
    "recipientKind" TEXT,
    "recipientValue" TEXT,
    "replyToMessageKey" TEXT,
    "text" TEXT NOT NULL,
    "state" TEXT NOT NULL DEFAULT 'QUEUED',
    "outcomeCode" TEXT,
    "retriable" BOOLEAN,
    "retryAfterMs" INTEGER,
    "detail" TEXT,
    "tombstone" BOOLEAN NOT NULL DEFAULT false,
    "lastStep" TEXT,
    "leaseToken" TEXT,
    "anchorObservationId" TEXT,
    "appVersionName" TEXT,
    "notAfter" TIMESTAMPTZ(3) NOT NULL,
    "queuedAt" TIMESTAMPTZ(3) NOT NULL,
    "startedAt" TIMESTAMPTZ(3),
    "tapIntendedAt" TIMESTAMPTZ(3),
    "tappedAt" TIMESTAMPTZ(3),
    "verifyingSince" TIMESTAMPTZ(3),
    "settledAt" TIMESTAMPTZ(3),
    "cancelledAt" TIMESTAMPTZ(3),
    "correlationId" TEXT NOT NULL,
    "createdAt" TIMESTAMPTZ(3) NOT NULL DEFAULT CURRENT_TIMESTAMP,
    "updatedAt" TIMESTAMPTZ(3) NOT NULL,

    CONSTRAINT "intents_pkey" PRIMARY KEY ("id")
);

-- CreateTable
CREATE TABLE IF NOT EXISTS "action_journal" (
    "id" TEXT NOT NULL,
    "tenantId" TEXT NOT NULL,
    "deviceId" TEXT NOT NULL,
    "intentId" TEXT,
    "jobId" TEXT,
    "leaseHolder" TEXT,
    "leaseToken" TEXT,
    "seq" INTEGER NOT NULL,
    "step" TEXT NOT NULL,
    "status" TEXT NOT NULL,
    "code" TEXT,
    "backend" TEXT,
    "durationMs" INTEGER,
    "evidenceId" TEXT,
    "actorKind" TEXT NOT NULL,
    "actorId" TEXT NOT NULL,
    "at" TIMESTAMPTZ(3) NOT NULL,

    CONSTRAINT "action_journal_pkey" PRIMARY KEY ("id")
);

-- CreateTable
CREATE TABLE IF NOT EXISTS "evidence" (
    "id" TEXT NOT NULL,
    "tenantId" TEXT NOT NULL,
    "deviceId" TEXT NOT NULL,
    "intentId" TEXT,
    "threadId" TEXT,
    "kind" TEXT NOT NULL,
    "path" TEXT NOT NULL,
    "sha256" TEXT NOT NULL,
    "bytes" INTEGER NOT NULL,
    "width" INTEGER,
    "height" INTEGER,
    "cropped" BOOLEAN NOT NULL DEFAULT false,
    "capturedAt" TIMESTAMPTZ(3) NOT NULL,
    "expiresAt" TIMESTAMPTZ(3) NOT NULL,
    "deletedAt" TIMESTAMPTZ(3),

    CONSTRAINT "evidence_pkey" PRIMARY KEY ("id")
);

-- CreateTable
CREATE TABLE IF NOT EXISTS "validated_app_versions" (
    "id" TEXT NOT NULL,
    "tenantId" TEXT NOT NULL,
    "packageName" TEXT NOT NULL,
    "versionName" TEXT NOT NULL,
    "side" TEXT NOT NULL,
    "firstSeenAt" TIMESTAMPTZ(3) NOT NULL,
    "requiredTurns" INTEGER NOT NULL,
    "canaryTurns" INTEGER NOT NULL DEFAULT 0,
    "canarySuccesses" INTEGER NOT NULL DEFAULT 0,
    "canaryWrongSends" INTEGER NOT NULL DEFAULT 0,
    "lastCountedTurnAt" TIMESTAMPTZ(3),
    "validatedAt" TIMESTAMPTZ(3),
    "validatedBy" TEXT,
    "fixturesRef" TEXT,
    "note" TEXT,

    CONSTRAINT "validated_app_versions_pkey" PRIMARY KEY ("id")
);

-- CreateIndex
CREATE UNIQUE INDEX IF NOT EXISTS "devices_tenantId_serial_key" ON "devices"("tenantId", "serial");

-- CreateIndex
CREATE INDEX IF NOT EXISTS "app_accounts_tenantId_channel_role_idx" ON "app_accounts"("tenantId", "channel", "role");

-- CreateIndex
CREATE INDEX IF NOT EXISTS "app_accounts_tenantId_deviceId_idx" ON "app_accounts"("tenantId", "deviceId");

-- CreateIndex
CREATE INDEX IF NOT EXISTS "threads_tenantId_contactId_idx" ON "threads"("tenantId", "contactId");

-- CreateIndex
CREATE UNIQUE INDEX IF NOT EXISTS "threads_tenantId_appAccountId_conversationKey_key" ON "threads"("tenantId", "appAccountId", "conversationKey");

-- CreateIndex
CREATE UNIQUE INDEX IF NOT EXISTS "thread_tombstones_tenantId_appAccountId_conversationKeyHmac_key" ON "thread_tombstones"("tenantId", "appAccountId", "conversationKeyHmac", "keyId");

-- CreateIndex
CREATE INDEX IF NOT EXISTS "observed_messages_tenantId_threadId_createdAt_idx" ON "observed_messages"("tenantId", "threadId", "createdAt");

-- CreateIndex
CREATE INDEX IF NOT EXISTS "observed_messages_tenantId_state_nextRepublishAt_idx" ON "observed_messages"("tenantId", "state", "nextRepublishAt");

-- CreateIndex
CREATE INDEX IF NOT EXISTS "observed_messages_tenantId_probeRunId_idx" ON "observed_messages"("tenantId", "probeRunId");

-- CreateIndex
CREATE UNIQUE INDEX IF NOT EXISTS "observed_messages_tenantId_appAccountId_messageKey_key" ON "observed_messages"("tenantId", "appAccountId", "messageKey");

-- CreateIndex
CREATE INDEX IF NOT EXISTS "intents_tenantId_state_priority_queuedAt_idx" ON "intents"("tenantId", "state", "priority", "queuedAt");

-- CreateIndex
CREATE INDEX IF NOT EXISTS "intents_tenantId_appAccountId_tapIntendedAt_idx" ON "intents"("tenantId", "appAccountId", "tapIntendedAt");

-- CreateIndex
CREATE UNIQUE INDEX IF NOT EXISTS "intents_tenantId_turnId_key" ON "intents"("tenantId", "turnId");

-- CreateIndex
CREATE INDEX IF NOT EXISTS "action_journal_tenantId_deviceId_at_idx" ON "action_journal"("tenantId", "deviceId", "at");

-- CreateIndex
CREATE INDEX IF NOT EXISTS "action_journal_tenantId_intentId_seq_idx" ON "action_journal"("tenantId", "intentId", "seq");

-- CreateIndex
CREATE INDEX IF NOT EXISTS "action_journal_tenantId_step_at_idx" ON "action_journal"("tenantId", "step", "at");

-- CreateIndex
CREATE INDEX IF NOT EXISTS "evidence_tenantId_expiresAt_idx" ON "evidence"("tenantId", "expiresAt");

-- CreateIndex
CREATE INDEX IF NOT EXISTS "evidence_tenantId_intentId_idx" ON "evidence"("tenantId", "intentId");

-- CreateIndex
CREATE INDEX IF NOT EXISTS "evidence_tenantId_capturedAt_idx" ON "evidence"("tenantId", "capturedAt");

-- CreateIndex (D324: keyed by side too; Prisma truncates the name to 63 characters)
CREATE UNIQUE INDEX IF NOT EXISTS "validated_app_versions_tenantId_packageName_side_versionNam_key" ON "validated_app_versions"("tenantId", "packageName", "side", "versionName");

-- AddForeignKey
ALTER TABLE "app_accounts" DROP CONSTRAINT IF EXISTS "app_accounts_deviceId_fkey";
ALTER TABLE "app_accounts" ADD CONSTRAINT "app_accounts_deviceId_fkey" FOREIGN KEY ("deviceId") REFERENCES "devices"("id") ON DELETE RESTRICT ON UPDATE CASCADE;

-- AddForeignKey
ALTER TABLE "app_accounts" DROP CONSTRAINT IF EXISTS "app_accounts_probeCounterpartId_fkey";
ALTER TABLE "app_accounts" ADD CONSTRAINT "app_accounts_probeCounterpartId_fkey" FOREIGN KEY ("probeCounterpartId") REFERENCES "app_accounts"("id") ON DELETE SET NULL ON UPDATE CASCADE;

-- AddForeignKey
ALTER TABLE "threads" DROP CONSTRAINT IF EXISTS "threads_appAccountId_fkey";
ALTER TABLE "threads" ADD CONSTRAINT "threads_appAccountId_fkey" FOREIGN KEY ("appAccountId") REFERENCES "app_accounts"("id") ON DELETE RESTRICT ON UPDATE CASCADE;

-- AddForeignKey
ALTER TABLE "threads" DROP CONSTRAINT IF EXISTS "threads_watermarkObservationId_fkey";
ALTER TABLE "threads" ADD CONSTRAINT "threads_watermarkObservationId_fkey" FOREIGN KEY ("watermarkObservationId") REFERENCES "observed_messages"("id") ON DELETE SET NULL ON UPDATE CASCADE;

-- AddForeignKey
ALTER TABLE "thread_tombstones" DROP CONSTRAINT IF EXISTS "thread_tombstones_appAccountId_fkey";
ALTER TABLE "thread_tombstones" ADD CONSTRAINT "thread_tombstones_appAccountId_fkey" FOREIGN KEY ("appAccountId") REFERENCES "app_accounts"("id") ON DELETE RESTRICT ON UPDATE CASCADE;

-- AddForeignKey
ALTER TABLE "observed_messages" DROP CONSTRAINT IF EXISTS "observed_messages_appAccountId_fkey";
ALTER TABLE "observed_messages" ADD CONSTRAINT "observed_messages_appAccountId_fkey" FOREIGN KEY ("appAccountId") REFERENCES "app_accounts"("id") ON DELETE RESTRICT ON UPDATE CASCADE;

-- AddForeignKey
ALTER TABLE "observed_messages" DROP CONSTRAINT IF EXISTS "observed_messages_threadId_fkey";
ALTER TABLE "observed_messages" ADD CONSTRAINT "observed_messages_threadId_fkey" FOREIGN KEY ("threadId") REFERENCES "threads"("id") ON DELETE CASCADE ON UPDATE CASCADE;

-- AddForeignKey
ALTER TABLE "observed_messages" DROP CONSTRAINT IF EXISTS "observed_messages_targetObservationId_fkey";
ALTER TABLE "observed_messages" ADD CONSTRAINT "observed_messages_targetObservationId_fkey" FOREIGN KEY ("targetObservationId") REFERENCES "observed_messages"("id") ON DELETE SET NULL ON UPDATE CASCADE;

-- AddForeignKey
ALTER TABLE "observed_messages" DROP CONSTRAINT IF EXISTS "observed_messages_intentId_fkey";
ALTER TABLE "observed_messages" ADD CONSTRAINT "observed_messages_intentId_fkey" FOREIGN KEY ("intentId") REFERENCES "intents"("id") ON DELETE SET NULL ON UPDATE CASCADE;

-- AddForeignKey
ALTER TABLE "intents" DROP CONSTRAINT IF EXISTS "intents_appAccountId_fkey";
ALTER TABLE "intents" ADD CONSTRAINT "intents_appAccountId_fkey" FOREIGN KEY ("appAccountId") REFERENCES "app_accounts"("id") ON DELETE RESTRICT ON UPDATE CASCADE;

-- AddForeignKey
ALTER TABLE "intents" DROP CONSTRAINT IF EXISTS "intents_threadId_fkey";
ALTER TABLE "intents" ADD CONSTRAINT "intents_threadId_fkey" FOREIGN KEY ("threadId") REFERENCES "threads"("id") ON DELETE SET NULL ON UPDATE CASCADE;

-- AddForeignKey
ALTER TABLE "action_journal" DROP CONSTRAINT IF EXISTS "action_journal_deviceId_fkey";
ALTER TABLE "action_journal" ADD CONSTRAINT "action_journal_deviceId_fkey" FOREIGN KEY ("deviceId") REFERENCES "devices"("id") ON DELETE RESTRICT ON UPDATE CASCADE;

-- AddForeignKey
ALTER TABLE "action_journal" DROP CONSTRAINT IF EXISTS "action_journal_intentId_fkey";
ALTER TABLE "action_journal" ADD CONSTRAINT "action_journal_intentId_fkey" FOREIGN KEY ("intentId") REFERENCES "intents"("id") ON DELETE CASCADE ON UPDATE CASCADE;

-- AddForeignKey
ALTER TABLE "action_journal" DROP CONSTRAINT IF EXISTS "action_journal_evidenceId_fkey";
ALTER TABLE "action_journal" ADD CONSTRAINT "action_journal_evidenceId_fkey" FOREIGN KEY ("evidenceId") REFERENCES "evidence"("id") ON DELETE SET NULL ON UPDATE CASCADE;

-- AddForeignKey
ALTER TABLE "evidence" DROP CONSTRAINT IF EXISTS "evidence_deviceId_fkey";
ALTER TABLE "evidence" ADD CONSTRAINT "evidence_deviceId_fkey" FOREIGN KEY ("deviceId") REFERENCES "devices"("id") ON DELETE RESTRICT ON UPDATE CASCADE;

-- AddForeignKey
ALTER TABLE "evidence" DROP CONSTRAINT IF EXISTS "evidence_intentId_fkey";
ALTER TABLE "evidence" ADD CONSTRAINT "evidence_intentId_fkey" FOREIGN KEY ("intentId") REFERENCES "intents"("id") ON DELETE RESTRICT ON UPDATE CASCADE;

-- One live account per (tenant, package, Android user); removed rows stay for the ledger.
CREATE UNIQUE INDEX IF NOT EXISTS "app_accounts_one_live" ON "app_accounts"("tenantId", "packageName", "androidUserId")
    WHERE "removedAt" IS NULL;
-- One expected outbound observation per intent (written at TAP_INTENDED).
CREATE UNIQUE INDEX IF NOT EXISTS "observed_messages_one_expected" ON "observed_messages"("tenantId", "intentId")
    WHERE "intentId" IS NOT NULL;
-- A probe run sends exactly one probe message.
CREATE UNIQUE INDEX IF NOT EXISTS "intents_one_probe_send" ON "intents"("tenantId", "probeRunId")
    WHERE "kind" = 'PROBE_SEND';
-- At most one intent past QUEUED per device app account (maxConcurrentSends = 1, one screen).
CREATE UNIQUE INDEX IF NOT EXISTS "intents_one_running" ON "intents"("tenantId", "appAccountId")
    WHERE "state" IN ('RUNNING', 'VERIFYING');
ALTER TABLE "intents" DROP CONSTRAINT IF EXISTS "intents_kind_shape_check";
ALTER TABLE "intents" ADD CONSTRAINT "intents_kind_shape_check" CHECK (
     ("kind" = 'REPLY' AND "turnId" IS NOT NULL AND ("tombstone" OR ("appAccountId" IS NOT NULL AND "recipientKind" IS NOT NULL AND "recipientValue" IS NOT NULL AND "author" IS NOT NULL)))
  OR ("kind" = 'PROBE_SEND' AND "turnId" IS NULL AND "probeRunId" IS NOT NULL AND "probeToken" IS NOT NULL AND NOT "tombstone"
      AND "appAccountId" IS NOT NULL AND "recipientKind" IS NOT NULL AND "recipientValue" IS NOT NULL));
ALTER TABLE "intents" DROP CONSTRAINT IF EXISTS "intents_retriable_check";
ALTER TABLE "intents" ADD CONSTRAINT "intents_retriable_check" CHECK ("retriable" IS NULL OR "state" = 'FAILED');
ALTER TABLE "observed_messages" DROP CONSTRAINT IF EXISTS "observed_messages_log_reason_check";
ALTER TABLE "observed_messages" ADD CONSTRAINT "observed_messages_log_reason_check" CHECK (("state" = 'LOGGED') = ("logReason" IS NOT NULL));

-- Enum columns (D2, §6.0(b)): one CHECK per column; values = the §6.5(h) / §4.3 vocabularies (test: baseline-checks.spec.ts).
ALTER TABLE "devices" DROP CONSTRAINT IF EXISTS "devices_mode_check";
ALTER TABLE "devices" ADD CONSTRAINT "devices_mode_check" CHECK ("mode" IN ('AUTO', 'PAUSED'));
ALTER TABLE "devices" DROP CONSTRAINT IF EXISTS "devices_lastState_check";
ALTER TABLE "devices" ADD CONSTRAINT "devices_lastState_check" CHECK ("lastState" IN ('absent', 'unauthorized', 'offline', 'online', 'ready'));
ALTER TABLE "app_accounts" DROP CONSTRAINT IF EXISTS "app_accounts_channel_check";
ALTER TABLE "app_accounts" ADD CONSTRAINT "app_accounts_channel_check" CHECK ("channel" IN ('WHATSAPP', 'INSTAGRAM'));
ALTER TABLE "app_accounts" DROP CONSTRAINT IF EXISTS "app_accounts_role_check";
ALTER TABLE "app_accounts" ADD CONSTRAINT "app_accounts_role_check" CHECK ("role" IN ('BUSINESS', 'PROBE'));
ALTER TABLE "app_accounts" DROP CONSTRAINT IF EXISTS "app_accounts_packageName_check";
ALTER TABLE "app_accounts" ADD CONSTRAINT "app_accounts_packageName_check" CHECK ("packageName" IN ('com.whatsapp.w4b', 'com.whatsapp', 'com.instagram.android', 'com.instagram.lite'));
ALTER TABLE "app_accounts" DROP CONSTRAINT IF EXISTS "app_accounts_identityKind_check";
ALTER TABLE "app_accounts" ADD CONSTRAINT "app_accounts_identityKind_check" CHECK ("identityKind" IN ('PHONE_E164', 'IG_USERNAME'));
ALTER TABLE "app_accounts" DROP CONSTRAINT IF EXISTS "app_accounts_mode_check";
ALTER TABLE "app_accounts" ADD CONSTRAINT "app_accounts_mode_check" CHECK ("mode" IN ('AUTO', 'HUMAN_ONLY'));
ALTER TABLE "app_accounts" DROP CONSTRAINT IF EXISTS "app_accounts_modeReason_check";
ALTER TABLE "app_accounts" ADD CONSTRAINT "app_accounts_modeReason_check" CHECK ("modeReason" IN ('OPERATOR', 'UNKNOWN_DIALOG'));
ALTER TABLE "app_accounts" DROP CONSTRAINT IF EXISTS "app_accounts_haltReason_check";
ALTER TABLE "app_accounts" ADD CONSTRAINT "app_accounts_haltReason_check" CHECK ("haltReason" IN ('TRY_AGAIN_LATER', 'TEMPORARY_BLOCK', 'LOGGED_OUT', 'VERIFICATION_REQUIRED'));
ALTER TABLE "threads" DROP CONSTRAINT IF EXISTS "threads_keySource_check";
ALTER TABLE "threads" ADD CONSTRAINT "threads_keySource_check" CHECK ("keySource" IN ('NOTIFICATION_SHORTCUT', 'NOTIFICATION_CONVERSATION_ID', 'TITLE_NUMBER', 'IG_THREAD_ID'));
ALTER TABLE "threads" DROP CONSTRAINT IF EXISTS "threads_identityKind_check";
ALTER TABLE "threads" ADD CONSTRAINT "threads_identityKind_check" CHECK ("identityKind" IN ('PHONE_E164', 'IG_USERNAME'));
ALTER TABLE "observed_messages" DROP CONSTRAINT IF EXISTS "observed_messages_direction_check";
ALTER TABLE "observed_messages" ADD CONSTRAINT "observed_messages_direction_check" CHECK ("direction" IN ('INBOUND', 'OUTBOUND'));
ALTER TABLE "observed_messages" DROP CONSTRAINT IF EXISTS "observed_messages_kind_check";
ALTER TABLE "observed_messages" ADD CONSTRAINT "observed_messages_kind_check" CHECK ("kind" IN ('TEXT', 'MEDIA', 'EDIT', 'DELETE', 'REACTION', 'CALL', 'SYSTEM'));
ALTER TABLE "observed_messages" DROP CONSTRAINT IF EXISTS "observed_messages_mediaKind_check";
ALTER TABLE "observed_messages" ADD CONSTRAINT "observed_messages_mediaKind_check" CHECK ("mediaKind" IN ('image', 'video', 'audio', 'voice-note', 'document', 'sticker', 'other'));
ALTER TABLE "observed_messages" DROP CONSTRAINT IF EXISTS "observed_messages_firstSource_check";
ALTER TABLE "observed_messages" ADD CONSTRAINT "observed_messages_firstSource_check" CHECK ("firstSource" IN ('NOTIFICATION', 'THREAD_READ', 'SEND'));
ALTER TABLE "observed_messages" DROP CONSTRAINT IF EXISTS "observed_messages_state_check";
ALTER TABLE "observed_messages" ADD CONSTRAINT "observed_messages_state_check" CHECK ("state" IN ('EXPECTED', 'CONFIRMED', 'ECHO_PENDING', 'ECHO', 'FORWARDED', 'INGESTED', 'FORWARD_FAILED', 'LOGGED'));
ALTER TABLE "observed_messages" DROP CONSTRAINT IF EXISTS "observed_messages_logReason_check";
ALTER TABLE "observed_messages" ADD CONSTRAINT "observed_messages_logReason_check" CHECK ("logReason" IN ('GROUP_THREAD', 'NON_MESSAGE_KIND', 'PROBE_MARKER_MISSING', 'PROBE_SIDE', 'APP_AUTOMATION', 'CANARY_OBSERVE_ONLY'));
ALTER TABLE "observed_messages" DROP CONSTRAINT IF EXISTS "observed_messages_suppressionReason_check";
ALTER TABLE "observed_messages" ADD CONSTRAINT "observed_messages_suppressionReason_check" CHECK ("suppressionReason" IN ('FIRST_SYNC', 'WEAK_IDENTITY', 'MEDIA_ONLY', 'MESSAGE_REQUEST'));
ALTER TABLE "intents" DROP CONSTRAINT IF EXISTS "intents_kind_check";
ALTER TABLE "intents" ADD CONSTRAINT "intents_kind_check" CHECK ("kind" IN ('REPLY', 'PROBE_SEND'));
ALTER TABLE "intents" DROP CONSTRAINT IF EXISTS "intents_priority_check";
ALTER TABLE "intents" ADD CONSTRAINT "intents_priority_check" CHECK ("priority" IN ('REPLY', 'PROBE'));
ALTER TABLE "intents" DROP CONSTRAINT IF EXISTS "intents_probeDepth_check";
ALTER TABLE "intents" ADD CONSTRAINT "intents_probeDepth_check" CHECK ("probeDepth" IN ('transport', 'full'));
ALTER TABLE "intents" DROP CONSTRAINT IF EXISTS "intents_author_check";
ALTER TABLE "intents" ADD CONSTRAINT "intents_author_check" CHECK ("author" IN ('AI', 'OPERATOR', 'SYSTEM'));
ALTER TABLE "intents" DROP CONSTRAINT IF EXISTS "intents_recipientKind_check";
ALTER TABLE "intents" ADD CONSTRAINT "intents_recipientKind_check" CHECK ("recipientKind" IN ('PHONE_E164', 'IG_USERNAME'));
ALTER TABLE "intents" DROP CONSTRAINT IF EXISTS "intents_state_check";
ALTER TABLE "intents" ADD CONSTRAINT "intents_state_check" CHECK ("state" IN ('QUEUED', 'RUNNING', 'VERIFYING', 'SENT', 'UNCONFIRMED', 'FAILED'));
ALTER TABLE "intents" DROP CONSTRAINT IF EXISTS "intents_outcomeCode_check";
ALTER TABLE "intents" ADD CONSTRAINT "intents_outcomeCode_check" CHECK ("outcomeCode" IN ('INVALID_RECIPIENT', 'ACCOUNT_PAUSED', 'SUPPRESSED', 'APP_CAP_REACHED', 'REPLY_TARGET_UNKNOWN', 'WEAK_RECIPIENT', 'GROUP_THREAD', 'UNVALIDATED_APP_VERSION', 'CHANNEL_HUMAN_ONLY', 'CHANNEL_HALTED', 'RISK_NOT_ACCEPTED', 'TEXT_TOO_LONG', 'CANCELLED', 'PAUSED', 'STALE', 'OPTED_OUT', 'SENDS_HALTED', 'AI_OFF', 'ACCOUNT_AI_OFF', 'CLOSED', 'NOT_PENDING', 'TEXT_FIDELITY', 'TEXT_MISMATCH', 'RECIPIENT_MISMATCH', 'RECIPIENT_UNKNOWN', 'REJECTED', 'SYSTEMIC', 'NEVER_ARRIVED', 'GATEWAY_REJECTED', 'TRANSIENT', 'EXPIRED', 'INTENT_EXPIRED', 'PERMIT_TIMEOUT', 'DEVICE_UNAVAILABLE', 'FLOW_ABORTED', 'RATE_LIMITED', 'OUTCOME_UNKNOWN', 'PROCESS_RESTARTED', 'INTERRUPTED_AFTER_TAP', 'QUEUED_ON_DEVICE', 'TEXT_FIELD_CHANGED'));
ALTER TABLE "intents" DROP CONSTRAINT IF EXISTS "intents_lastStep_check";
ALTER TABLE "intents" ADD CONSTRAINT "intents_lastStep_check" CHECK ("lastStep" IN ('LEASE_ACQUIRED', 'WAKE', 'VERSION_CHECK', 'OPEN_THREAD', 'VERIFY_SCREEN', 'VERIFY_RECIPIENT', 'READ_CONTACT_INFO', 'READ_THREAD', 'CHECK_STALE', 'VERIFY_DRAFT', 'PERMIT', 'TAP_INTENDED', 'SET_TEXT', 'VERIFY_TEXT', 'TAP_DONE', 'VERIFY_BUBBLE', 'CAPTURE_EVIDENCE', 'FINAL_READ', 'CLEAR_COMPOSE', 'GO_HOME', 'LEASE_RELEASED', 'LEASE_LOST', 'RECONCILE_READ', 'CHAT_LIST_READ', 'ACCEPT_MESSAGE_REQUEST', 'DIALOG_ACTION', 'RESTRICTION_DETECTED', 'LOGIN_CHECK', 'FUNCTIONAL_READ', 'BACKEND_SWITCH', 'IME_RESET', 'RESTART_RECOVERY', 'RECOVERY_RUNG', 'MANUAL_INPUT'));
ALTER TABLE "action_journal" DROP CONSTRAINT IF EXISTS "action_journal_leaseHolder_check";
ALTER TABLE "action_journal" ADD CONSTRAINT "action_journal_leaseHolder_check" CHECK ("leaseHolder" IN ('MANUAL', 'RECOVERY', 'REPLY', 'RECONCILE', 'K2_CHECK', 'PROBE'));
ALTER TABLE "action_journal" DROP CONSTRAINT IF EXISTS "action_journal_step_check";
ALTER TABLE "action_journal" ADD CONSTRAINT "action_journal_step_check" CHECK ("step" IN ('LEASE_ACQUIRED', 'WAKE', 'VERSION_CHECK', 'OPEN_THREAD', 'VERIFY_SCREEN', 'VERIFY_RECIPIENT', 'READ_CONTACT_INFO', 'READ_THREAD', 'CHECK_STALE', 'VERIFY_DRAFT', 'PERMIT', 'TAP_INTENDED', 'SET_TEXT', 'VERIFY_TEXT', 'TAP_DONE', 'VERIFY_BUBBLE', 'CAPTURE_EVIDENCE', 'FINAL_READ', 'CLEAR_COMPOSE', 'GO_HOME', 'LEASE_RELEASED', 'LEASE_LOST', 'RECONCILE_READ', 'CHAT_LIST_READ', 'ACCEPT_MESSAGE_REQUEST', 'DIALOG_ACTION', 'RESTRICTION_DETECTED', 'LOGIN_CHECK', 'FUNCTIONAL_READ', 'BACKEND_SWITCH', 'IME_RESET', 'RESTART_RECOVERY', 'RECOVERY_RUNG', 'MANUAL_INPUT'));
ALTER TABLE "action_journal" DROP CONSTRAINT IF EXISTS "action_journal_status_check";
ALTER TABLE "action_journal" ADD CONSTRAINT "action_journal_status_check" CHECK ("status" IN ('OK', 'FAILED', 'SKIPPED'));
ALTER TABLE "action_journal" DROP CONSTRAINT IF EXISTS "action_journal_backend_check";
ALTER TABLE "action_journal" ADD CONSTRAINT "action_journal_backend_check" CHECK ("backend" IN ('appium', 'raw-adb'));
ALTER TABLE "evidence" DROP CONSTRAINT IF EXISTS "evidence_kind_check";
ALTER TABLE "evidence" ADD CONSTRAINT "evidence_kind_check" CHECK ("kind" IN ('SCREENSHOT', 'PAGE_SOURCE'));
ALTER TABLE "validated_app_versions" DROP CONSTRAINT IF EXISTS "validated_app_versions_packageName_check";
ALTER TABLE "validated_app_versions" ADD CONSTRAINT "validated_app_versions_packageName_check" CHECK ("packageName" IN ('com.whatsapp.w4b', 'com.whatsapp', 'com.instagram.android', 'com.instagram.lite'));
ALTER TABLE "validated_app_versions" DROP CONSTRAINT IF EXISTS "validated_app_versions_side_check";
ALTER TABLE "validated_app_versions" ADD CONSTRAINT "validated_app_versions_side_check" CHECK ("side" IN ('BUSINESS', 'PROBE'));
```

`down.sql` is the down of contracts §6.5(b) plus the shared tables of §3.4.1, children first, every statement
`IF EXISTS`:

`v2/services/phone/prisma/migrations/20261002000000_baseline/down.sql`:

```sql
-- v2/services/phone/prisma/migrations/20261002000000_baseline/down.sql
-- Reverts the baseline exactly. Idempotent: every statement is IF EXISTS; children before parents.
DROP TABLE IF EXISTS "action_journal";
DROP TABLE IF EXISTS "evidence";
ALTER TABLE IF EXISTS "threads" DROP CONSTRAINT IF EXISTS "threads_watermarkObservationId_fkey";
DROP TABLE IF EXISTS "observed_messages";
DROP TABLE IF EXISTS "intents";
DROP TABLE IF EXISTS "thread_tombstones";
DROP TABLE IF EXISTS "threads";
DROP TABLE IF EXISTS "app_accounts";
DROP TABLE IF EXISTS "devices";
DROP TABLE IF EXISTS "validated_app_versions";
-- shared tables (@jeeta/persistence-pg) — contracts §3.4.1
DROP TRIGGER IF EXISTS "audit_log_no_update" ON "audit_log";
DROP FUNCTION IF EXISTS "audit_log_no_update"();
DROP TABLE IF EXISTS "audit_log";
DROP TABLE IF EXISTS "jobs";
DROP TABLE IF EXISTS "processed_commands";
DROP TABLE IF EXISTS "consumed_events";
DROP TABLE IF EXISTS "outbox";
```

`v2/services/phone/src/adapters/outbound/persistence/prisma-client.ts`:

```ts
// v2/services/phone/src/adapters/outbound/persistence/prisma-client.ts
import { PrismaPg } from '@prisma/adapter-pg';
import { PrismaClient } from './generated/client';

export type { PrismaClient } from './generated/client';

/** Prisma 7: the driver adapter is mandatory; the URL is passed in, never read from env here (contracts §11 b.6).
 *  The pool size is DB_POOL_MAX (contracts §9.2: passed to PrismaPg, never as a URL parameter). A test passes its
 *  suite's schema: Prisma 7.10.0 qualifies model queries with the adapter's schema (default `public`), and the
 *  search_path of TestSchema.runtimeUrl reaches raw SQL only (D82). Production passes no schema. */
export function createPrismaClient(connectionString: string, opts: { max: number; schema?: string }): PrismaClient {
  return new PrismaClient({
    adapter: new PrismaPg({ connectionString, max: opts.max }, opts.schema === undefined ? undefined : { schema: opts.schema }),
  });
}
```

Generate the client, from `v2/`: `pnpm --filter @jeeta/phone prisma:generate`
Expected: a line starting `✔ Generated Prisma Client (7.10.0) to ./src/adapters/outbound/persistence/generated`.

- [ ] **Step 4: Run it and see it pass, then prove the round trip on a real PostgreSQL**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs test/migrations`
Expected: `Tests: 3 passed, 3 total`.

Round trip up → down → up against a throwaway PostgreSQL 16.15 (run from `v2/services/phone`):

```bash
docker run -d --name jeeta-v2-05-pg --label jeeta-v2-05=1 -e POSTGRES_PASSWORD=pw -p 127.0.0.1:55433:5432 postgres:16.15-alpine
until docker exec jeeta-v2-05-pg psql -U postgres -Atc 'select 1' >/dev/null 2>&1; do sleep 1; done; sleep 2
docker exec jeeta-v2-05-pg psql -U postgres -c 'CREATE DATABASE v2_phone' -c 'CREATE DATABASE v2_phone_shadow'
# contracts §3.4 / §9.2 (D81): every v2 service's prisma.config.ts and migration CLIs use DATABASE_URL
export DATABASE_URL=postgresql://postgres:pw@127.0.0.1:55433/v2_phone
export SHADOW_DATABASE_URL=postgresql://postgres:pw@127.0.0.1:55433/v2_phone_shadow
# jeeta-migration-roundtrip creates and drops its throw-away rt_phone_<hex> database through this URL (contracts §3.4)
export ADMIN_DATABASE_URL=postgresql://postgres:pw@127.0.0.1:55433/postgres
cat > /tmp/phone-catalog.sql <<'EOF'
SELECT 'col '||table_name||'.'||column_name||' '||data_type||' '||is_nullable||' '||coalesce(column_default,'') FROM information_schema.columns WHERE table_schema='public' AND table_name<>'_prisma_migrations'
UNION ALL SELECT 'con '||conrelid::regclass||' '||conname||' '||pg_get_constraintdef(oid) FROM pg_constraint WHERE connamespace='public'::regnamespace AND conrelid::regclass::text<>'_prisma_migrations'
UNION ALL SELECT 'idx '||indexname||' '||indexdef FROM pg_indexes WHERE schemaname='public' AND tablename<>'_prisma_migrations'
UNION ALL SELECT 'fn '||proname FROM pg_proc WHERE pronamespace='public'::regnamespace
UNION ALL SELECT 'trg '||tgname FROM pg_trigger WHERE NOT tgisinternal
ORDER BY 1;
EOF
snap() { docker exec -i jeeta-v2-05-pg psql -U postgres -d v2_phone -At -v ON_ERROR_STOP=1 < /tmp/phone-catalog.sql > "$1"; wc -l < "$1"; }
pnpm migrate:up && snap /tmp/phone-s1.txt
pnpm migrate:up
pnpm migrate:down && snap /tmp/phone-s2.txt
docker exec -i jeeta-v2-05-pg psql -U postgres -d v2_phone -v ON_ERROR_STOP=1 -q -1 < prisma/migrations/20261002000000_baseline/down.sql && echo "second down: no-op"
pnpm migrate:up && snap /tmp/phone-s3.txt && diff /tmp/phone-s1.txt /tmp/phone-s3.txt && echo "catalog identical"
docker exec jeeta-v2-05-pg psql -U postgres -d v2_phone -c "INSERT INTO devices (id,\"tenantId\",serial,label,mode,\"firstSeenAt\") VALUES ('d1','t1','s1','x','BOGUS',now())" 2>&1 | grep -o 'devices_mode_check'
pnpm exec prisma migrate diff --config prisma.config.ts --from-migrations prisma/migrations --to-schema prisma/schema.prisma --exit-code && echo "parity OK"
pnpm exec jeeta-migration-roundtrip --service-dir . --url-env DATABASE_URL
docker rm -f jeeta-v2-05-pg
```

Expected, in order: `383`; the second `migrate:up` prints `No pending migrations to apply.`; `0` after the down;
`second down: no-op`; `383` then `catalog identical`; `devices_mode_check` (the `CHECK` refuses a value outside
`DEVICE_MODES`); `parity OK`; `round trip OK for phone`; the container name.

- [ ] **Step 5: Commit**

```bash
git add v2/services/phone/prisma v2/services/phone/prisma.config.ts \
  v2/services/phone/src/adapters/outbound/persistence/prisma-client.ts v2/services/phone/test/migrations \
  && git commit -m "feat(v2-phone): add the phone schema and its reversible baseline migration"
```

### Task 3: Device dump parsers and their success markers

**Files:**
- Create: `v2/services/phone/src/domain/device/markers.ts`, `battery.ts`, `thermal.ts`, `screen.ts`, `foreground.ts`, `connectivity.ts` (all under `v2/services/phone/src/domain/device/`)
- Create: `v2/services/phone/src/domain/notifications/markers.ts`
- Create: `v2/services/phone/test/fakes/fake-adb.fake.ts`
- Test: `v2/services/phone/src/domain/device/device-dumps.spec.ts`

**Interfaces:**
- Consumes: `THERMAL_STATUSES`, `CONNECTIVITY_STATES` (contracts §6.5(h)) and the device port types `AdbPort`, `AdbCall`, `AdbResult`, `AdbErrorCode`, `AdbDeviceEntry`, `LeaseGuard` (contracts §6.5(e), file `v2/libs/contracts/src/ports/device.ts`) from `@jeeta/contracts` (plan 01a).
- Produces: `BATTERY_MARKER`, `THERMAL_MARKER`, `DEVICEIDLE_SCREEN_MARKER`, `WINDOW_FOCUS_MARKER`, `CONNECTIVITY_MARKER`, `AM_START_OK_MARKER` (`domain/device/markers.ts`); `interface BatteryReading { pct: number | null; charging: boolean; plugged: boolean; tempC: number | null; status: number | null }`, `parseBatteryDump(text: string): BatteryReading | null`; `type PhoneThermalStatus`, `parseThermalStatus(text: string): PhoneThermalStatus | null`, `thermalAtLeast(status: PhoneThermalStatus | null, floor: PhoneThermalStatus): boolean`; `parseScreenOn(text: string): boolean | null`; `interface ForegroundReading { readable: boolean; packageName: string | null }`, `parseForegroundPackage(text: string): ForegroundReading`; `type PhoneConnectivity`, `parseConnectivity(text: string): PhoneConnectivity | null`; `NOTIFICATION_DUMP_MARKER` (`domain/notifications/markers.ts`); test double `class FakeAdb implements AdbPort` (`calls`, `serverUp`, `devices`, `setHandler(h)`, `argsOf(i)`), `type FakeAdbAnswer = string | { error: AdbErrorCode }`, `type FakeAdbHandler`, and the synthetic dump builders `DUMPS.battery|thermal|deviceidle|window|connectivity`.

Every format below was read in the AOSP sources and checked against an Android 14 (API 34) emulator with
platform-tools 37.0.1; the screen state comes from `dumpsys deviceidle` (`mScreenOn`) because `dumpsys power` is
about 220 KB per call (Contract addition C7). The test data is synthetic (no device of a person).

- [ ] **Step 1: Write the failing test**

`v2/services/phone/src/domain/device/device-dumps.spec.ts`:

```ts
// v2/services/phone/src/domain/device/device-dumps.spec.ts
import { DUMPS } from '../../../test/fakes/fake-adb.fake';
import { parseBatteryDump } from './battery';
import { parseConnectivity } from './connectivity';
import { parseForegroundPackage } from './foreground';
import { parseScreenOn } from './screen';
import { parseThermalStatus, thermalAtLeast } from './thermal';

describe('dumpsys battery', () => {
  it('reads level, status, power source and tenths of a degree', () => {
    expect(parseBatteryDump(DUMPS.battery({ level: 64, status: 2, usb: true, tempTenths: 312 }))).toEqual({
      pct: 64, charging: true, plugged: true, tempC: 31.2, status: 2,
    });
  });
  it('a full battery counts as charging; not-charging (4) and discharging (3) do not', () => {
    expect(parseBatteryDump(DUMPS.battery({ level: 100, status: 5, usb: true }))?.charging).toBe(true);
    expect(parseBatteryDump(DUMPS.battery({ level: 80, status: 4, usb: true }))?.charging).toBe(false);
    expect(parseBatteryDump(DUMPS.battery({ level: 50, status: 3, usb: false }))).toMatchObject({ charging: false, plugged: false });
  });
  it('does not mistake "Capacity level" or "Charging state" for level or status', () => {
    const dump = DUMPS.battery({ level: 42, status: 3, usb: false });
    expect(parseBatteryDump(dump)).toMatchObject({ pct: 42, status: 3 });
  });
  it('an unreadable dump is null, never an empty battery', () => {
    expect(parseBatteryDump('')).toBeNull();
    expect(parseBatteryDump('Can\'t find service: battery')).toBeNull();
  });
});

describe('dumpsys thermalservice', () => {
  it('maps the status number onto THERMAL_STATUSES', () => {
    expect(parseThermalStatus(DUMPS.thermal(0))).toBe('none');
    expect(parseThermalStatus(DUMPS.thermal(3))).toBe('severe');
    expect(parseThermalStatus(DUMPS.thermal(6))).toBe('shutdown');
    expect(parseThermalStatus(DUMPS.thermal(9))).toBeNull();
    expect(parseThermalStatus('garbage')).toBeNull();
  });
  it('orders the statuses (D199: moderate blocks recovery, severe pages)', () => {
    expect(thermalAtLeast('moderate', 'moderate')).toBe(true);
    expect(thermalAtLeast('light', 'moderate')).toBe(false);
    expect(thermalAtLeast('critical', 'severe')).toBe(true);
    expect(thermalAtLeast(null, 'severe')).toBe(false);
  });
});

describe('dumpsys deviceidle (screen)', () => {
  it('reads mScreenOn', () => {
    expect(parseScreenOn(DUMPS.deviceidle(true))).toBe(true);
    expect(parseScreenOn(DUMPS.deviceidle(false))).toBe(false);
    expect(parseScreenOn('mScreenOnX=true')).toBeNull();
  });
});

describe('dumpsys window displays (foreground)', () => {
  it('takes the package of an activity window', () => {
    expect(parseForegroundPackage(DUMPS.window('com.example.launcher/com.example.launcher.Main'))).toEqual({ readable: true, packageName: 'com.example.launcher' });
  });
  it('a focus without a package (null, a system window) is readable but has no package', () => {
    expect(parseForegroundPackage(DUMPS.window(null))).toEqual({ readable: true, packageName: null });
    expect(parseForegroundPackage(DUMPS.window('NotificationShade'))).toEqual({ readable: true, packageName: null });
  });
  it('strips " EXITING" and refuses a dump without mCurrentFocus', () => {
    expect(parseForegroundPackage('  mCurrentFocus=Window{1a2b u0 com.example.app/.Act EXITING}').packageName).toBe('com.example.app');
    expect(parseForegroundPackage('nothing here')).toEqual({ readable: false, packageName: null });
  });
});

describe('dumpsys connectivity', () => {
  it('follows the active default network to its type', () => {
    expect(parseConnectivity(DUMPS.connectivity(100, 'WIFI'))).toBe('wifi');
    expect(parseConnectivity(DUMPS.connectivity(101, 'MOBILE'))).toBe('cellular');
    expect(parseConnectivity(DUMPS.connectivity(102, 'ETHERNET'))).toBe('ethernet');
    expect(parseConnectivity(DUMPS.connectivity(103, 'BLUETOOTH'))).toBe('unknown');
  });
  it('none means none; no marker means unreadable', () => {
    expect(parseConnectivity('Active default network: none\n')).toBe('none');
    expect(parseConnectivity('')).toBeNull();
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/domain/device/device-dumps.spec.ts`
Expected: FAIL with `Cannot find module '../../../test/fakes/fake-adb.fake' from 'src/domain/device/device-dumps.spec.ts'`.

- [ ] **Step 3: Implement**

`v2/services/phone/src/domain/device/markers.ts`:

```ts
// v2/services/phone/src/domain/device/markers.ts
/** Positive success markers of the read-only device reads (spec §7.5 "adb çağrıları": `exec-out` carries no exit
 *  code, so a read counts only when its marker is present). Each literal was checked against the AOSP source and
 *  an Android 14 (API 34) emulator with platform-tools 37.0.1 (plan 05). */
export const BATTERY_MARKER = 'Current Battery Service state:';            // BatteryService.dumpInternal
export const THERMAL_MARKER = /^Thermal Status: \d+$/m;                     // ThermalManagerService.dumpInternal
export const DEVICEIDLE_SCREEN_MARKER = /^\s*mScreenOn=(?:true|false)$/m;   // DeviceIdleController.dump
export const WINDOW_FOCUS_MARKER = /^\s*mCurrentFocus=/m;                   // DisplayContent.dump (`dumpsys window displays`)
export const CONNECTIVITY_MARKER = /^Active default network: (?:\d+|none)$/m; // ConnectivityService.doDump
export const AM_START_OK_MARKER = 'Status: ok';                              // `am start -W`
```

`v2/services/phone/src/domain/device/battery.ts`:

```ts
// v2/services/phone/src/domain/device/battery.ts
import { BATTERY_MARKER } from './markers';

/** android.hardware.health BatteryStatus: CHARGING = 2, FULL = 5 (UNKNOWN 1, DISCHARGING 3, NOT_CHARGING 4). */
const STATUS_CHARGING = 2;
const STATUS_FULL = 5;
const POWER_SOURCES = ['AC powered', 'USB powered', 'Wireless powered', 'Dock powered'] as const;

export interface BatteryReading {
  pct: number | null;          // level / scale × 100, rounded
  charging: boolean;           // status CHARGING or FULL
  plugged: boolean;            // any power source online
  tempC: number | null;        // `temperature` is tenths of a degree Celsius
  status: number | null;       // raw BatteryStatus
}

function field(text: string, name: string): string | null {
  const escaped = name.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
  const m = new RegExp(`^\\s*${escaped}: (.*)$`, 'm').exec(text);
  return m?.[1]?.trim() ?? null;
}
function int(value: string | null): number | null {
  if (value === null || !/^-?\d+$/.test(value)) return null;
  return Number(value);
}

/** Parses `dumpsys battery`. null when the marker is missing (an unreadable dump is never "battery empty"). */
export function parseBatteryDump(text: string): BatteryReading | null {
  if (!text.includes(BATTERY_MARKER)) return null;
  const level = int(field(text, 'level'));
  const scale = int(field(text, 'scale'));
  const status = int(field(text, 'status'));
  const temperature = int(field(text, 'temperature'));
  return {
    pct: level !== null && scale !== null && scale > 0 ? Math.round((level * 100) / scale) : null,
    charging: status === STATUS_CHARGING || status === STATUS_FULL,
    plugged: POWER_SOURCES.some((source) => field(text, source) === 'true'),
    tempC: temperature === null ? null : temperature / 10,
    status,
  };
}
```

`v2/services/phone/src/domain/device/thermal.ts`:

```ts
// v2/services/phone/src/domain/device/thermal.ts
import { THERMAL_STATUSES } from '@jeeta/contracts';

export type PhoneThermalStatus = (typeof THERMAL_STATUSES)[number];

/** `dumpsys thermalservice` prints "Thermal Status: <n>", n = PowerManager.THERMAL_STATUS_* (0 none … 6 shutdown). */
export function parseThermalStatus(text: string): PhoneThermalStatus | null {
  const m = /^Thermal Status: (\d+)$/m.exec(text);
  if (!m?.[1]) return null;
  return THERMAL_STATUSES[Number(m[1])] ?? null;
}

/** Spec §9.5 / D199: `moderate` or worse blocks automatic recovery; `severe` or worse is the P1 heat alarm. */
export function thermalAtLeast(status: PhoneThermalStatus | null, floor: PhoneThermalStatus): boolean {
  return status !== null && THERMAL_STATUSES.indexOf(status) >= THERMAL_STATUSES.indexOf(floor);
}
```

`v2/services/phone/src/domain/device/screen.ts`:

```ts
// v2/services/phone/src/domain/device/screen.ts
/** `dumpsys deviceidle` prints "  mScreenOn=<bool>" = PowerManager.isInteractive() (DeviceIdleController
 *  .updateInteractivityLocked). 2.8 KB against the 217 KB of `dumpsys power`, so it is the 5 s screen read. */
export function parseScreenOn(text: string): boolean | null {
  const m = /^\s*mScreenOn=(true|false)$/m.exec(text);
  return m ? m[1] === 'true' : null;
}
```

`v2/services/phone/src/domain/device/foreground.ts`:

```ts
// v2/services/phone/src/domain/device/foreground.ts
const PACKAGE_RE = /^[A-Za-z][A-Za-z0-9_]*(?:\.[A-Za-z0-9_]+)+$/;

export interface ForegroundReading { readable: boolean; packageName: string | null }

/** `dumpsys window displays` → "  mCurrentFocus=Window{<hash> u<user> <title>[ EXITING]}" or "mCurrentFocus=null".
 *  An activity window's title is "<package>/<activity>"; other windows (NotificationShade, a toast) have no package. */
export function parseForegroundPackage(text: string): ForegroundReading {
  const m = /^\s*mCurrentFocus=(.*)$/m.exec(text);
  if (!m) return { readable: false, packageName: null };
  const value = (m[1] ?? '').trim();
  const w = /^Window\{[0-9a-f]+ u\d+ (.+?)(?: EXITING)?\}$/.exec(value);
  if (!w?.[1]) return { readable: true, packageName: null };
  const title = w[1];
  const candidate = title.includes('/') ? title.slice(0, title.indexOf('/')) : title;
  return { readable: true, packageName: PACKAGE_RE.test(candidate) ? candidate : null };
}
```

`v2/services/phone/src/domain/device/connectivity.ts`:

```ts
// v2/services/phone/src/domain/device/connectivity.ts
import type { CONNECTIVITY_STATES } from '@jeeta/contracts';

export type PhoneConnectivity = (typeof CONNECTIVITY_STATES)[number];

const NETWORK_TYPES: Readonly<Record<string, PhoneConnectivity>> = { WIFI: 'wifi', MOBILE: 'cellular', ETHERNET: 'ethernet' };

/** `dumpsys connectivity`: "Active default network: <netId>|none", then under "Current Networks:" one line per network,
 *  "NetworkAgentInfo{network{<netId>}  handle{…}  ni{<TYPE> <STATE> …} …" (NetworkAgentInfo.toString). */
export function parseConnectivity(text: string): PhoneConnectivity | null {
  const active = /^Active default network: (\d+|none)$/m.exec(text);
  if (!active?.[1]) return null;
  if (active[1] === 'none') return 'none';
  const line = new RegExp(`NetworkAgentInfo\\{network\\{${active[1]}\\}.*?\\sni\\{([A-Z_]+)`).exec(text);
  if (!line?.[1]) return 'unknown';
  return NETWORK_TYPES[line[1]] ?? 'unknown';
}
```

The notification marker is the dump's header line, not the list header (Contract addition C8):

`v2/services/phone/src/domain/notifications/markers.ts`:

```ts
// v2/services/phone/src/domain/notifications/markers.ts
/** `dumpsys notification` success marker (contracts §6.5(e)). NotificationManagerService.dumpImpl ALWAYS prints this
 *  header first, filtered or not; the "  Notification List:" line is printed only when the device holds at least one
 *  notification, so it must never be the marker: an empty notification list is "no messages", not "unreadable". */
export const NOTIFICATION_DUMP_MARKER = 'Current Notification Manager state';
```

The `AdbPort` double used by every application test of this plan (it applies the port's marker rule and records each
argv exactly):

Owner of the phone's application-test `AdbPort` double: this service-local `FakeAdb` (plan 11 consumes it), not
`ScriptedAdb` from `@jeeta/test-kit` (plan 01c Task 4, contracts §3.8). `ScriptedAdb` answers from steps fixed at
construction, matched on the argv the real adapter hands adb (`['-s', serial, 'exec-out', …args]`); the liveness tests
need answers computed per call from state the test changes between ticks (a battery level that falls, a server that
goes down, a device list that empties) and assert the port-level `call.args`. `ScriptedAdb` stays the double for
tests of code that only needs a fixed script; this file does not re-implement it.

`v2/services/phone/test/fakes/fake-adb.fake.ts`:

```ts
// v2/services/phone/test/fakes/fake-adb.fake.ts
import type { AdbCall, AdbDeviceEntry, AdbErrorCode, AdbPort, AdbResult, LeaseGuard } from '@jeeta/contracts';

/** What the fake answers for one argv: the device's stdout, or an adb error code. */
export type FakeAdbAnswer = string | { error: AdbErrorCode };
export type FakeAdbHandler = (args: readonly string[]) => FakeAdbAnswer;

/** AdbPort double for application tests: answers execOut from a handler, applies the port's marker rule and the
 *  LeaseGuard rule, and records every call (argv byte for byte). */
export class FakeAdb implements AdbPort {
  readonly calls: Array<{ serial: string; args: readonly string[]; guarded: boolean }> = [];
  serverUp = true;
  devices: AdbDeviceEntry[] = [];

  constructor(private handler: FakeAdbHandler = () => ({ error: 'SPAWN_FAILED' })) {}

  setHandler(handler: FakeAdbHandler): void {
    this.handler = handler;
  }

  serverVersion(): Promise<AdbResult> {
    return Promise.resolve(this.serverUp
      ? { ok: true, stdout: new TextEncoder().encode('0029'), text: '0029', durationMs: 1 }
      : { ok: false, code: 'SERVER_UNREACHABLE', message: 'refused', durationMs: 1 });
  }

  listDevices(): Promise<{ ok: true; devices: AdbDeviceEntry[]; durationMs: number } | { ok: false; code: AdbErrorCode; message: string; durationMs: number }> {
    return Promise.resolve(this.serverUp ? { ok: true, devices: [...this.devices], durationMs: 1 } : { ok: false, code: 'SERVER_UNREACHABLE', message: 'refused', durationMs: 1 });
  }

  execOut(call: AdbCall & { serial: string }, guard: LeaseGuard | null): Promise<AdbResult> {
    this.calls.push({ serial: call.serial, args: [...call.args], guarded: guard !== null });
    if (guard && !guard.isCurrent()) return Promise.resolve({ ok: false, code: 'LEASE_STALE', message: 'stale', durationMs: 0 });
    const answer = this.handler(call.args);
    if (typeof answer !== 'string') return Promise.resolve({ ok: false, code: answer.error, message: answer.error, durationMs: 2 });
    const stdout = new TextEncoder().encode(answer);
    const marker = call.successMarker;
    const present = marker === null ? stdout.length > 0 : typeof marker === 'string' ? answer.includes(marker) : marker.test(answer);
    return Promise.resolve(present
      ? { ok: true, stdout, text: answer, durationMs: 2 }
      : { ok: false, code: 'MARKER_MISSING', message: 'marker missing', durationMs: 2 });
  }

  reconnect(): Promise<AdbResult> {
    return Promise.resolve({ ok: true, stdout: new Uint8Array(), text: '', durationMs: 1 });
  }

  reboot(_serial: string, _timeoutMs: number, guard: LeaseGuard): Promise<AdbResult> {
    return Promise.resolve(guard.isCurrent() ? { ok: true, stdout: new Uint8Array(), text: '', durationMs: 1 } : { ok: false, code: 'LEASE_STALE', message: 'stale', durationMs: 0 });
  }

  forceStop(_serial: string, _pkg: string, guard: LeaseGuard): Promise<AdbResult> {
    return this.reboot('', 0, guard);
  }

  argsOf(index: number): readonly string[] {
    return this.calls[index]?.args ?? [];
  }
}

/** Synthetic outputs of the device reads (formats from AOSP and an Android 14 emulator; no real device data). */
export const DUMPS = {
  battery: (o: { level: number; status: number; usb: boolean; tempTenths?: number }): string => [
    'Current Battery Service state:', '  AC powered: false', `  USB powered: ${String(o.usb)}`, '  Wireless powered: false',
    '  Dock powered: false', '  Max charging current: 500000', `  status: ${o.status}`, '  health: 2', '  present: true',
    `  level: ${o.level}`, '  scale: 100', '  voltage: 4200', `  temperature: ${o.tempTenths ?? 250}`, '  technology: Li-ion',
    '  Charging state: 1', '  Charging policy: 1', '  Capacity level: 3', '',
  ].join('\n'),
  thermal: (n: number): string => `IsStatusOverride: false\nThermalEventListeners:\n\tcallbacks: 1\nThermal Status: ${n}\nCached temperatures:\n`,
  deviceidle: (on: boolean): string => `  mState=ACTIVE mLightState=ACTIVE\n  mScreenOn=${String(on)}\n  mScreenLocked=false\n  mCharging=true\n`,
  window: (title: string | null): string => `WINDOW MANAGER DISPLAY CONTENTS (dumpsys window displays)\n  mLayoutSeq=5\n  mCurrentFocus=${title === null ? 'null' : `Window{2312892 u0 ${title}}`}\n  mFocusedApp=null\n`,
  connectivity: (netId: number | 'none', type = 'WIFI'): string => `NetworkProviders for:\n\nActive default network: ${netId}\n\nCurrent Networks:\n  NetworkAgentInfo{network{${netId}}  handle{4329}  ni{${type} CONNECTED extra: } created=2026-10-02T00:00:00Z  lp{{InterfaceName: wlan0}}  nc{[ Transports: ${type} ]}  factorySerialNumber=1}\n`,
} as const;
```

- [ ] **Step 4: Run it and see it pass**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/domain/device/device-dumps.spec.ts`
Expected: `Tests: 12 passed, 12 total`.

- [ ] **Step 5: Commit**

```bash
git add v2/services/phone/src/domain/device v2/services/phone/src/domain/notifications v2/services/phone/test/fakes/fake-adb.fake.ts \
  && git commit -m "feat(v2-phone): parse the battery, thermal, screen, focus and connectivity dumps by their markers"
```

### Task 4: adb host protocol, device state, charging time and the risk gate parser

**Files:**
- Create: `v2/services/phone/src/domain/device/adb-protocol.ts`, `v2/services/phone/src/domain/device/device-state.ts`, `v2/services/phone/src/domain/device/charging.ts`
- Create: `v2/services/phone/src/domain/risk/risk-gate.ts`
- Test: `v2/services/phone/src/domain/device/adb-protocol.spec.ts`, `v2/services/phone/src/domain/device/device-state.spec.ts`, `v2/services/phone/src/domain/risk/risk-gate.spec.ts`

**Interfaces:**
- Consumes: `AdbDeviceEntry`, `DeviceState` (`DEVICE_STATES`), `MetaRiskAcceptedValueSchema` (contracts §5.5, the value of `v2-control/metaRiskAccepted`) from `@jeeta/contracts` (plan 01a).
- Produces: `encodeHostRequest(service: string): string`, `type HostReplyHead`, `parseHostReplyHead(buffer: string): HostReplyHead`, `takeFrame(buffer: string): { payload: string; rest: string } | null`, `class FrameDecoder { push(chunk: string): string[] }`, `parseDeviceList(payload: string): AdbDeviceEntry[]`; `ROUND_TRIP_FAILURES_NOT_READY = 3`, `interface DeviceObservation { adbState: AdbDeviceEntry['state'] | null; booted: boolean | null; roundTripFailures: number }`, `deriveDeviceState(o): { state: DeviceState; reason: string | null }`, `chooseActiveSerial(input: { configured: string | null; known: ReadonlyArray<{ serial: string; firstSeenAt: Date }>; listed: ReadonlyArray<AdbDeviceEntry> }): string | null`; `CHARGE_CAP_GUARD_PCT = 78`, `interface ChargingInput { plugged: boolean; charging: boolean; pct: number | null }`, `class ChargingTracker { observe(input: ChargingInput, nowMs: number): number }`; `parseRiskAccepted(raw: string | null): { accepted: boolean; acceptedAt: string | null }`, `RISK_GATE_STALE_MS = 60_000` (Contract addition C18).

The answers in `adb-protocol.spec.ts` are the bytes platform-tools 37.0.1 returned (`host:version` → `OKAY00040029`).
The device-state mapping and the active-device rule are Contract addition C5; the charge-cap guard is C6.

- [ ] **Step 1: Write the failing tests**

`v2/services/phone/src/domain/device/adb-protocol.spec.ts`:

```ts
// v2/services/phone/src/domain/device/adb-protocol.spec.ts
import { encodeHostRequest, FrameDecoder, parseDeviceList, parseHostReplyHead, takeFrame } from './adb-protocol';

describe('adb host protocol', () => {
  it('prefixes a request with its length in 4 hex digits', () => {
    expect(encodeHostRequest('host:version')).toBe('000chost:version');
    expect(encodeHostRequest('host:track-devices')).toBe('0012host:track-devices');
    expect(() => encodeHostRequest('host:\nx')).toThrow();
  });
  it('splits the answers proven against platform-tools 37.0.1', () => {
    const version = parseHostReplyHead('OKAY00040029');
    expect(version.kind).toBe('okay');
    expect(version.kind === 'okay' && takeFrame(version.rest)?.payload).toBe('0029');
    expect(parseHostReplyHead('FAIL0019device \'nosuch\' not found')).toEqual({ kind: 'fail', message: 'device \'nosuch\' not found' });
    expect(parseHostReplyHead('OKA')).toEqual({ kind: 'incomplete' });
    expect(parseHostReplyHead('FAIL00')).toEqual({ kind: 'fail', message: null });
  });
  it('reassembles track-devices frames split anywhere', () => {
    const d = new FrameDecoder();
    expect(d.push('0015emulator-55')).toEqual([]);
    expect(d.push('54\tdevice\n0000001b')).toEqual(['emulator-5554\tdevice\n', '']);
    expect(d.push('emulator-5554\tunauthorized\n')).toEqual(['emulator-5554\tunauthorized\n']);
  });
  it('maps device states, including the no-permissions help text and states outside the union', () => {
    expect(parseDeviceList('A1\tdevice\nB2\toffline\nC3\tunauthorized\nD4\tno permissions (missing udev rules? user is in the plugdev group); see [http://developer.android.com/tools/device.html]\nE5\tauthorizing\nF6\trecovery\n'))
      .toEqual([
        { serial: 'A1', state: 'device', model: null }, { serial: 'B2', state: 'offline', model: null },
        { serial: 'C3', state: 'unauthorized', model: null }, { serial: 'D4', state: 'no permissions', model: null },
        { serial: 'E5', state: 'unknown', model: null }, { serial: 'F6', state: 'recovery', model: null },
      ]);
    expect(parseDeviceList('')).toEqual([]);
  });
});
```

`v2/services/phone/src/domain/device/device-state.spec.ts`:

```ts
// v2/services/phone/src/domain/device/device-state.spec.ts
import { ChargingTracker, CHARGE_CAP_GUARD_PCT } from './charging';
import { chooseActiveSerial, deriveDeviceState, ROUND_TRIP_FAILURES_NOT_READY } from './device-state';

describe('deriveDeviceState', () => {
  it('maps the adb list onto DEVICE_STATES', () => {
    expect(deriveDeviceState({ adbState: null, booted: null, roundTripFailures: 0 })).toEqual({ state: 'absent', reason: 'NOT_LISTED' });
    expect(deriveDeviceState({ adbState: 'unauthorized', booted: null, roundTripFailures: 0 }).state).toBe('unauthorized');
    expect(deriveDeviceState({ adbState: 'no permissions', booted: null, roundTripFailures: 0 })).toEqual({ state: 'unauthorized', reason: 'NO_PERMISSIONS' });
    expect(deriveDeviceState({ adbState: 'offline', booted: null, roundTripFailures: 0 })).toEqual({ state: 'offline', reason: 'OFFLINE' });
    expect(deriveDeviceState({ adbState: 'recovery', booted: null, roundTripFailures: 0 }).state).toBe('offline');
    expect(deriveDeviceState({ adbState: 'unknown', booted: null, roundTripFailures: 0 }).state).toBe('offline');
  });
  it('ready needs a booted, answering device; otherwise online', () => {
    expect(deriveDeviceState({ adbState: 'device', booted: true, roundTripFailures: 0 })).toEqual({ state: 'ready', reason: null });
    expect(deriveDeviceState({ adbState: 'device', booted: false, roundTripFailures: 0 })).toEqual({ state: 'online', reason: 'BOOTING' });
    expect(deriveDeviceState({ adbState: 'device', booted: true, roundTripFailures: ROUND_TRIP_FAILURES_NOT_READY })).toEqual({ state: 'online', reason: 'ROUND_TRIP_FAILING' });
  });
});

describe('chooseActiveSerial', () => {
  const t = (iso: string): Date => new Date(iso);
  it('PHONE_DEVICE_SERIAL wins, then the oldest known device, then the first listed serial', () => {
    expect(chooseActiveSerial({ configured: 'CFG', known: [{ serial: 'OLD', firstSeenAt: t('2026-01-01T00:00:00Z') }], listed: [] })).toBe('CFG');
    expect(chooseActiveSerial({ configured: null, known: [{ serial: 'NEW', firstSeenAt: t('2026-05-01T00:00:00Z') }, { serial: 'OLD', firstSeenAt: t('2026-01-01T00:00:00Z') }], listed: [] })).toBe('OLD');
    expect(chooseActiveSerial({ configured: null, known: [], listed: [{ serial: 'ZZ', state: 'device', model: null }, { serial: 'AA', state: 'offline', model: null }] })).toBe('AA');
    expect(chooseActiveSerial({ configured: null, known: [], listed: [] })).toBeNull();
  });
});

describe('ChargingTracker (spec §12.3 "şarj olmuyor", with the 80 % cap of §12.2)', () => {
  it('counts plugged-and-not-charging time below the cap, monotonic', () => {
    const c = new ChargingTracker();
    expect(c.observe({ plugged: true, charging: false, pct: 50 }, 1_000)).toBe(0);
    expect(c.observe({ plugged: true, charging: false, pct: 49 }, 301_001)).toBe(300_001);
  });
  it('resets when charging, unplugged, or at the cap', () => {
    const c = new ChargingTracker();
    c.observe({ plugged: true, charging: false, pct: 50 }, 0);
    expect(c.observe({ plugged: true, charging: true, pct: 51 }, 10_000)).toBe(0);
    c.observe({ plugged: true, charging: false, pct: 50 }, 20_000);
    expect(c.observe({ plugged: false, charging: false, pct: 50 }, 30_000)).toBe(0);
    expect(c.observe({ plugged: true, charging: false, pct: CHARGE_CAP_GUARD_PCT }, 40_000)).toBe(0);
    expect(c.observe({ plugged: true, charging: false, pct: 80 }, 400_000)).toBe(0);
  });
});
```

`v2/services/phone/src/domain/risk/risk-gate.spec.ts`:

```ts
// v2/services/phone/src/domain/risk/risk-gate.spec.ts
import { parseRiskAccepted } from './risk-gate';

const VALID = JSON.stringify({
  acceptanceId: '01900000-0000-7000-8000-000000000101', operatorId: '01900000-0000-7000-8000-000000000102',
  item: 'META_TERMS_PHONE_CHANNELS', statementVersion: '2026-10-02', acceptedAt: '2026-10-02T10:00:00.000Z',
});

describe('parseRiskAccepted (spec §7.5 risk gate, fail-closed)', () => {
  it('a valid MetaRiskAcceptedValue opens the gate', () => {
    expect(parseRiskAccepted(VALID)).toEqual({ accepted: true, acceptedAt: '2026-10-02T10:00:00.000Z' });
  });
  it('absent, invalid JSON, a wrong item or a missing field keep it closed', () => {
    expect(parseRiskAccepted(null).accepted).toBe(false);
    expect(parseRiskAccepted('{').accepted).toBe(false);
    expect(parseRiskAccepted(JSON.stringify({ ...JSON.parse(VALID), item: 'SOMETHING_ELSE' })).accepted).toBe(false);
    expect(parseRiskAccepted(JSON.stringify({ accepted: true })).accepted).toBe(false);
  });
});
```

- [ ] **Step 2: Run them and see them fail**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/domain/device/adb-protocol.spec.ts src/domain/device/device-state.spec.ts src/domain/risk`
Expected: FAIL, three suites, with `Cannot find module './adb-protocol'`, `Cannot find module './charging'` and `Cannot find module './risk-gate'`.

- [ ] **Step 3: Implement**

`v2/services/phone/src/domain/device/adb-protocol.ts`:

```ts
// v2/services/phone/src/domain/device/adb-protocol.ts
import type { AdbDeviceEntry } from '@jeeta/contracts';

/** The adb server's host protocol (AOSP packages/modules/adb, "smart socket"): a request is a 4-hex-digit length and
 *  the service name; the answer is "OKAY" or "FAIL"; data travels as 4-hex-length-prefixed frames. Verified against
 *  platform-tools 37.0.1: host:version → "OKAY00040029"; host:devices → "OKAY0015emulator-5554\tdevice\n";
 *  host:track-devices → "OKAY" then one frame per change. Strings are latin1 (adb lengths count bytes). */
export function encodeHostRequest(service: string): string {
  if (!/^[\x20-\x7e]+$/.test(service) || service.length > 0xffff) throw new Error('adb host service must be printable ASCII');
  return service.length.toString(16).padStart(4, '0') + service;
}

export type HostReplyHead =
  | { kind: 'incomplete' }
  | { kind: 'okay'; rest: string }
  | { kind: 'fail'; message: string | null };   // null while the FAIL message is still incomplete

export function parseHostReplyHead(buffer: string): HostReplyHead {
  if (buffer.length < 4) return { kind: 'incomplete' };
  const status = buffer.slice(0, 4);
  if (status === 'OKAY') return { kind: 'okay', rest: buffer.slice(4) };
  if (status === 'FAIL') {
    const frame = takeFrame(buffer.slice(4));
    return { kind: 'fail', message: frame ? frame.payload : null };
  }
  return { kind: 'fail', message: `unexpected reply "${status.replace(/[^\x20-\x7e]/g, '?')}"` };
}

/** One length-prefixed frame from the start of `buffer`, or null when it is not complete yet. */
export function takeFrame(buffer: string): { payload: string; rest: string } | null {
  if (buffer.length < 4) return null;
  const head = buffer.slice(0, 4);
  if (!/^[0-9a-fA-F]{4}$/.test(head)) throw new Error('adb frame without a hex length');
  const length = parseInt(head, 16);
  if (buffer.length < 4 + length) return null;
  return { payload: buffer.slice(4, 4 + length), rest: buffer.slice(4 + length) };
}

/** Streaming frame splitter for host:track-devices (chunks may split or join frames anywhere). */
export class FrameDecoder {
  private buffer = '';
  push(chunk: string): string[] {
    this.buffer += chunk;
    const frames: string[] = [];
    for (;;) {
      const frame = takeFrame(this.buffer);
      if (!frame) return frames;
      frames.push(frame.payload);
      this.buffer = frame.rest;
    }
  }
}

const KNOWN_STATES: ReadonlyArray<AdbDeviceEntry['state']> = ['device', 'offline', 'unauthorized', 'recovery', 'bootloader'];

/** The short device list ("<serial>\t<state>\n" per device, transport.cpp append_transport). States outside the
 *  contract's union (host, rescue, sideload, authorizing, connecting, detached) become 'unknown'; "no permissions …"
 *  carries a help text after the words. */
export function parseDeviceList(payload: string): AdbDeviceEntry[] {
  const entries: AdbDeviceEntry[] = [];
  for (const line of payload.split('\n')) {
    const tab = line.indexOf('\t');
    if (tab <= 0) continue;
    const serial = line.slice(0, tab);
    const raw = line.slice(tab + 1).trim();
    const state: AdbDeviceEntry['state'] = raw.startsWith('no permissions')
      ? 'no permissions'
      : (KNOWN_STATES.find((s) => s === raw) ?? 'unknown');
    entries.push({ serial, state, model: null });
  }
  return entries;
}
```

`v2/services/phone/src/domain/device/device-state.ts`:

```ts
// v2/services/phone/src/domain/device/device-state.ts
import type { AdbDeviceEntry, DeviceState } from '@jeeta/contracts';

/** Consecutive failed round trips after which an adb-listed device is no longer `ready`. */
export const ROUND_TRIP_FAILURES_NOT_READY = 3;

export interface DeviceObservation {
  /** The device's line in the adb device list; null = the serial is not listed (USB unplugged, adb lost it). */
  adbState: AdbDeviceEntry['state'] | null;
  /** `getprop sys.boot_completed` = "1"; null before the first answer. */
  booted: boolean | null;
  roundTripFailures: number;
}

/** DEVICE_STATES (spec §7.5): absent | unauthorized | offline | online | ready (mapping: contracts Contract addition
 *  of plan 05). `ready` = listed as `device`, booted, and answering; `online` = listed as `device` but not ready. */
export function deriveDeviceState(o: DeviceObservation): { state: DeviceState; reason: string | null } {
  switch (o.adbState) {
    case null:
      return { state: 'absent', reason: 'NOT_LISTED' };
    case 'unauthorized':
      return { state: 'unauthorized', reason: 'UNAUTHORIZED' };
    case 'no permissions':
      return { state: 'unauthorized', reason: 'NO_PERMISSIONS' };
    case 'offline':
    case 'recovery':
    case 'bootloader':
    case 'unknown':
      return { state: 'offline', reason: o.adbState.toUpperCase() };
    case 'device':
      if (o.roundTripFailures >= ROUND_TRIP_FAILURES_NOT_READY) return { state: 'online', reason: 'ROUND_TRIP_FAILING' };
      if (o.booted !== true) return { state: 'online', reason: 'BOOTING' };
      return { state: 'ready', reason: null };
  }
}

/** The device row this process supervises (contracts Contract addition of plan 05): PHONE_DEVICE_SERIAL when set;
 *  otherwise the oldest known device; otherwise the first listed device (sorted by serial). Other serials are ignored. */
export function chooseActiveSerial(input: {
  configured: string | null; known: ReadonlyArray<{ serial: string; firstSeenAt: Date }>; listed: ReadonlyArray<AdbDeviceEntry>;
}): string | null {
  if (input.configured) return input.configured;
  const oldest = [...input.known].sort((a, b) => a.firstSeenAt.getTime() - b.firstSeenAt.getTime())[0];
  if (oldest) return oldest.serial;
  const first = [...input.listed].sort((a, b) => (a.serial < b.serial ? -1 : a.serial > b.serial ? 1 : 0))[0];
  return first?.serial ?? null;
}
```

`v2/services/phone/src/domain/device/charging.ts`:

```ts
// v2/services/phone/src/domain/device/charging.ts
/** Spec §12.2 keeps the phone at an 80 % charge limit: at the cap a plugged phone reports "not charging" on purpose.
 *  The "şarj olmuyor" rule (spec §12.3, P2 after 5 min) therefore counts only below the cap minus a 2-point margin. */
export const CHARGE_CAP_GUARD_PCT = 78;

export interface ChargingInput { plugged: boolean; charging: boolean; pct: number | null }

/** `notChargingForMs` of the `phone.charging` check: time since the phone was last seen charging, unplugged or at
 *  the cap; 0 while one of those holds. Monotonic milliseconds in, monotonic milliseconds out (spec §6.4). */
export class ChargingTracker {
  private sinceMs: number | null = null;

  observe(input: ChargingInput, nowMs: number): number {
    const notCharging = input.plugged && !input.charging && (input.pct === null || input.pct < CHARGE_CAP_GUARD_PCT);
    if (!notCharging) {
      this.sinceMs = null;
      return 0;
    }
    if (this.sinceMs === null) this.sinceMs = nowMs;
    return nowMs - this.sinceMs;
  }

  reset(): void {
    this.sinceMs = null;
  }
}
```

`v2/services/phone/src/domain/risk/risk-gate.ts`:

```ts
// v2/services/phone/src/domain/risk/risk-gate.ts
import { MetaRiskAcceptedValueSchema } from '@jeeta/contracts';

/** Contracts §5.5 "Absent / unreadable means … closed": a value not re-read for this long no longer opens the gate
 *  (auth re-asserts the key every CONTROL_REASSERT_MS = 30 s, the phone polls every 5 s). Contract addition C18. */
export const RISK_GATE_STALE_MS = 60_000;

/** Spec §7.5 "Risk kabul kapısı", contracts §5.5: KV v2-control/metaRiskAccepted, written only by auth. An absent
 *  key and an invalid value both mean "not accepted" (readers validate, contracts §5.5). */
export function parseRiskAccepted(raw: string | null): { accepted: boolean; acceptedAt: string | null } {
  if (raw === null) return { accepted: false, acceptedAt: null };
  let json: unknown;
  try {
    json = JSON.parse(raw);
  } catch {
    return { accepted: false, acceptedAt: null };
  }
  const parsed = MetaRiskAcceptedValueSchema.safeParse(json);
  return parsed.success ? { accepted: true, acceptedAt: parsed.data.acceptedAt } : { accepted: false, acceptedAt: null };
}
```

- [ ] **Step 4: Run them and see them pass**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/domain/device/adb-protocol.spec.ts src/domain/device/device-state.spec.ts src/domain/risk`
Expected: `Tests: 11 passed, 11 total`.

- [ ] **Step 5: Commit**

```bash
git add v2/services/phone/src/domain/device/adb-protocol.ts v2/services/phone/src/domain/device/adb-protocol.spec.ts \
  v2/services/phone/src/domain/device/device-state.ts v2/services/phone/src/domain/device/device-state.spec.ts \
  v2/services/phone/src/domain/device/charging.ts v2/services/phone/src/domain/risk \
  && git commit -m "feat(v2-phone): derive device state from the adb list and read the risk acceptance fail-closed"
```

### Task 5: The heartbeat check rules

**Files:**
- Create: `v2/services/phone/src/domain/health/phone-evaluators.ts`
- Test: `v2/services/phone/src/domain/health/phone-evaluators.spec.ts`

**Interfaces:**
- Consumes: `CheckState`, `DeviceState`, `Metrics` from `@jeeta/contracts` (plan 01a; contracts §2.5 `MetricsSchema` caps a string metric at 200 characters); `RISK_GATE_STALE_MS` (Task 4, `domain/risk/risk-gate.ts`).
- Produces: `interface CheckVerdict { state: CheckState; detail: string | null; metrics: Metrics }`; `SERVER_DOWN_AFTER_FAILURES = 3`; `RETENTION_STALE_MS = 7_200_000`; `evaluateControl(input: { accepted: boolean | null; readAgeMs: number | null }): CheckVerdict`; `interface ServerSample { up: boolean; latencyMs: number | null; consecutiveFailures: number; restarts: number | null }`; `evaluateAdbServer(s: ServerSample): CheckVerdict`; `evaluateAppiumServer(s: ServerSample): CheckVerdict`; `interface DeviceCheckInput { trackerConnected: boolean; state: DeviceState; reason: string | null; adbRoundTripMs: number | null; screenOn: boolean | null; connectivity: string; foregroundPackage: string | null }`; `evaluateDevice(d: DeviceCheckInput): CheckVerdict`; `interface BatteryCheckInput { pct: number | null; charging: boolean; tempC: number | null; thermalStatus: string | null; plugged: boolean }`; `evaluateBattery(b): CheckVerdict`; `evaluateCharging(c: { plugged: boolean; notChargingForMs: number }): CheckVerdict`; `interface SettingsCheckInput { deviceReachable: boolean; settingsDrift: number; driftedChecks: readonly string[]; attestationsDue: number }`; `evaluateDeviceSettings(s): CheckVerdict`; `evaluateRetention(lastOkAgeMs: number): CheckVerdict`.

These are the `down when` rules of contracts §6.5(f) for the checks this plan reports, with the metric keys the
monitor's derived checks read (`device.state`, `battery.pct`, `battery.tempC`, `battery.thermalStatus`,
`notChargingForMs`; contracts §6.6(h)). `phone.device` is red on the single sample that sees `absent`,
`unauthorized` or `offline` (spec §9.3); the P1s come from the monitor (plan 03), not from here. While the adb
device tracker is disconnected the device state is not observed, so `phone.device` says `unknown`, never `up`.

- [ ] **Step 1: Write the failing test**

`v2/services/phone/src/domain/health/phone-evaluators.spec.ts`:

```ts
// v2/services/phone/src/domain/health/phone-evaluators.spec.ts
import {
  evaluateAdbServer, evaluateAppiumServer, evaluateBattery, evaluateCharging, evaluateControl, evaluateDevice,
  evaluateDeviceSettings, evaluateRetention, RETENTION_STALE_MS,
} from './phone-evaluators';

const device = (over: Partial<Parameters<typeof evaluateDevice>[0]>) => evaluateDevice({
  trackerConnected: true, state: 'ready', reason: null, adbRoundTripMs: 30, screenOn: false, connectivity: 'wifi', foregroundPackage: null, ...over,
});

describe('phone heartbeat evaluators (contracts §6.5(f))', () => {
  it('phone.control is never down; unknown until read; the detail says accepted or not', () => {
    expect(evaluateControl({ accepted: null, readAgeMs: null })).toMatchObject({ state: 'unknown', detail: 'NOT_READ' });
    expect(evaluateControl({ accepted: false, readAgeMs: 900 })).toEqual({ state: 'up', detail: 'NOT_ACCEPTED', metrics: { metaRiskAccepted: false, controlReadAgeMs: 900 } });
    expect(evaluateControl({ accepted: true, readAgeMs: 10 }).detail).toBe('ACCEPTED');
    // contracts §5.5 "unreadable means closed": a read older than RISK_GATE_STALE_MS is no evidence (C11, C18)
    expect(evaluateControl({ accepted: false, readAgeMs: 60_001 })).toMatchObject({ state: 'unknown', detail: 'READ_STALE' });
  });
  it('the adb server and Appium go down after 3 consecutive failures, with the spec metric names', () => {
    expect(evaluateAdbServer({ up: false, latencyMs: null, consecutiveFailures: 2, restarts: 0 }).state).toBe('up');
    expect(evaluateAdbServer({ up: false, latencyMs: null, consecutiveFailures: 3, restarts: 1 })).toEqual({
      state: 'down', detail: 'FAILED_3_TIMES', metrics: { adbServer: 'down', adbServerLatencyMs: null, 'systemdRestarts.adb': 1 },
    });
    expect(evaluateAppiumServer({ up: true, latencyMs: 4, consecutiveFailures: 0, restarts: 2 }).metrics).toEqual({ appiumServer: 'up', appiumLatencyMs: 4, 'systemdRestarts.appium': 2 });
  });
  it('phone.device is down at once for absent, unauthorized and offline, unknown without the tracker', () => {
    expect(device({ state: 'absent', reason: 'NOT_LISTED' }).state).toBe('down');
    expect(device({ state: 'unauthorized' }).state).toBe('down');
    expect(device({ state: 'offline' }).state).toBe('down');
    expect(device({ state: 'online', reason: 'BOOTING' }).state).toBe('up');
    expect(device({ trackerConnected: false }).state).toBe('unknown');
    expect(device({}).metrics).toEqual({ 'device.state': 'ready', adbRoundTripMs: 30, screenOn: false, connectivity: 'wifi', foregroundPackage: null });
  });
  it('battery and charging are informational (never down) and carry the metric keys the monitor grades', () => {
    expect(evaluateBattery({ pct: 25, charging: false, tempC: 41, thermalStatus: 'severe', plugged: true })).toEqual({
      state: 'up', detail: null,
      metrics: { 'battery.pct': 25, 'battery.charging': false, 'battery.tempC': 41, 'battery.thermalStatus': 'severe', 'battery.plugged': true },
    });
    expect(evaluateCharging({ plugged: true, notChargingForMs: 400_000 })).toEqual({ state: 'up', detail: null, metrics: { 'battery.plugged': true, notChargingForMs: 400_000 } });
  });
  it('device settings: down on drift, unknown when the phone could not be read, metrics bounded', () => {
    expect(evaluateDeviceSettings({ deviceReachable: true, settingsDrift: 0, driftedChecks: [], attestationsDue: 2 }).state).toBe('up');
    expect(evaluateDeviceSettings({ deviceReachable: true, settingsDrift: 2, driftedChecks: ['locale-en', 'sim-lock'], attestationsDue: 0 }).metrics)
      .toEqual({ settingsDrift: 2, driftedChecks: 'locale-en,sim-lock', attestationsDue: 0 });
    expect(evaluateDeviceSettings({ deviceReachable: false, settingsDrift: 0, driftedChecks: [], attestationsDue: 0 }).state).toBe('unknown');
    const long = Array.from({ length: 40 }, () => 'wa-business-auto-messages-off');
    expect(String(evaluateDeviceSettings({ deviceReachable: true, settingsDrift: 40, driftedChecks: long, attestationsDue: 0 }).metrics['driftedChecks']).length).toBe(200);
  });
  it('retention is down after two missed hourly runs', () => {
    expect(evaluateRetention(RETENTION_STALE_MS).state).toBe('up');
    expect(evaluateRetention(RETENTION_STALE_MS + 1).state).toBe('down');
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/domain/health`
Expected: FAIL with `Cannot find module './phone-evaluators' from 'src/domain/health/phone-evaluators.spec.ts'`.

- [ ] **Step 3: Implement**

`v2/services/phone/src/domain/health/phone-evaluators.ts`:

```ts
// v2/services/phone/src/domain/health/phone-evaluators.ts
import type { CheckState, DeviceState, Metrics } from '@jeeta/contracts';
import { RISK_GATE_STALE_MS } from '../risk/risk-gate';

/** What a phone check evaluator returns; composition/checks.ts turns it into @jeeta/platform's Evaluation (ref null).
 *  Pure: every rule of contracts §6.5(f) for the checks plan 05 reports lives here and is unit-tested. */
export interface CheckVerdict { state: CheckState; detail: string | null; metrics: Metrics }

/** contracts §6.5(f) "down when `host:version` fails 3 consecutive seconds" (same rule for Appium's /status). */
export const SERVER_DOWN_AFTER_FAILURES = 3;
/** contracts §6.5(f) phone.retention: down when the last successful prune is older than 2 × its hourly interval. */
export const RETENTION_STALE_MS = 7_200_000;
/** MetricValueSchema caps a string metric at 200 characters (contracts §2.5). */
const METRIC_STRING_MAX = 200;

export function evaluateControl(input: { accepted: boolean | null; readAgeMs: number | null }): CheckVerdict {
  const metrics: Metrics = { metaRiskAccepted: input.accepted, controlReadAgeMs: input.readAgeMs };
  if (input.accepted === null) return { state: 'unknown', detail: 'NOT_READ', metrics };
  if (input.readAgeMs !== null && input.readAgeMs > RISK_GATE_STALE_MS) return { state: 'unknown', detail: 'READ_STALE', metrics };
  // "not accepted is not a failure" (contracts §6.5(f)): the check is up either way; the detail tells which.
  return { state: 'up', detail: input.accepted ? 'ACCEPTED' : 'NOT_ACCEPTED', metrics };
}

export interface ServerSample { up: boolean; latencyMs: number | null; consecutiveFailures: number; restarts: number | null }

function evaluateServer(s: ServerSample, prefix: 'adbServer' | 'appium', restartsKey: string, upKey: string): CheckVerdict {
  const metrics: Metrics = { [upKey]: s.up ? 'up' : 'down', [`${prefix}LatencyMs`]: s.latencyMs, [restartsKey]: s.restarts };
  if (s.consecutiveFailures >= SERVER_DOWN_AFTER_FAILURES) return { state: 'down', detail: `FAILED_${s.consecutiveFailures}_TIMES`, metrics };
  return { state: 'up', detail: s.up ? null : `FAILED_${s.consecutiveFailures}_TIMES`, metrics };
}
export const evaluateAdbServer = (s: ServerSample): CheckVerdict => evaluateServer(s, 'adbServer', 'systemdRestarts.adb', 'adbServer');
export const evaluateAppiumServer = (s: ServerSample): CheckVerdict => evaluateServer(s, 'appium', 'systemdRestarts.appium', 'appiumServer');

export interface DeviceCheckInput {
  trackerConnected: boolean;
  state: DeviceState;
  reason: string | null;
  adbRoundTripMs: number | null;
  screenOn: boolean | null;
  connectivity: string;
  foregroundPackage: string | null;
}
/** phone.device:<dev>: down at once for absent | unauthorized | offline (single sample, spec §9.3; the P1s are the
 *  monitor's derived checks, D234); unknown while the adb device tracker is disconnected (the state is not observed). */
export function evaluateDevice(d: DeviceCheckInput): CheckVerdict {
  const metrics: Metrics = {
    'device.state': d.state, adbRoundTripMs: d.adbRoundTripMs, screenOn: d.screenOn, connectivity: d.connectivity,
    foregroundPackage: d.foregroundPackage,
  };
  if (!d.trackerConnected) return { state: 'unknown', detail: 'ADB_TRACKER_DISCONNECTED', metrics };
  const down = d.state === 'absent' || d.state === 'unauthorized' || d.state === 'offline';
  return { state: down ? 'down' : 'up', detail: d.reason, metrics };
}

export interface BatteryCheckInput { pct: number | null; charging: boolean; tempC: number | null; thermalStatus: string | null; plugged: boolean }
/** phone.battery:<dev> is informational (P3, never down); monitor.battery-low / -hot grade it (contracts §6.6(h)). */
export function evaluateBattery(b: BatteryCheckInput): CheckVerdict {
  return {
    state: 'up', detail: null,
    metrics: { 'battery.pct': b.pct, 'battery.charging': b.charging, 'battery.tempC': b.tempC, 'battery.thermalStatus': b.thermalStatus, 'battery.plugged': b.plugged },
  };
}
/** phone.charging:<dev> is informational (P3, never down); monitor.not-charging grades notChargingForMs > 300000. */
export function evaluateCharging(c: { plugged: boolean; notChargingForMs: number }): CheckVerdict {
  return { state: 'up', detail: null, metrics: { 'battery.plugged': c.plugged, notChargingForMs: c.notChargingForMs } };
}

export interface SettingsCheckInput { deviceReachable: boolean; settingsDrift: number; driftedChecks: readonly string[]; attestationsDue: number }
export function evaluateDeviceSettings(s: SettingsCheckInput): CheckVerdict {
  const metrics: Metrics = {
    settingsDrift: s.settingsDrift, driftedChecks: s.driftedChecks.join(',').slice(0, METRIC_STRING_MAX), attestationsDue: s.attestationsDue,
  };
  if (!s.deviceReachable) return { state: 'unknown', detail: 'DEVICE_UNREACHABLE', metrics };
  return { state: s.settingsDrift > 0 ? 'down' : 'up', detail: s.settingsDrift > 0 ? 'SETTINGS_DRIFT' : null, metrics };
}

export function evaluateRetention(lastOkAgeMs: number): CheckVerdict {
  return { state: lastOkAgeMs > RETENTION_STALE_MS ? 'down' : 'up', detail: null, metrics: { lastOkAgeMs } };
}
```

- [ ] **Step 4: Run it and see it pass**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/domain/health`
Expected: `Tests: 6 passed, 6 total`.

- [ ] **Step 5: Commit**

```bash
git add v2/services/phone/src/domain/health && git commit -m "feat(v2-phone): add the heartbeat rules for adb, Appium, device, battery, settings and retention"
```

### Task 6: Application ports, the use-case context and the device repository contract

**Files:**
- Create: `v2/services/phone/src/application/ports/adb.port.ts`, `device.repository.port.ts`, `device-tracker.port.ts`, `risk-gate.port.ts`, `host-units.port.ts`, `host-inspector.port.ts`, `appium-server.port.ts`, `log.port.ts` (all under `v2/services/phone/src/application/ports/`)
- Create: `v2/services/phone/src/application/use-case-context.ts`
- Create: `v2/services/phone/test/fakes/in-memory-device.repository.fake.ts`, `v2/services/phone/test/fakes/fake-host.fake.ts`
- Create: `v2/services/phone/test/contracts/device-repository.contract.ts`
- Test: `v2/services/phone/test/contracts/device-repository.memory.spec.ts`

**Interfaces:**
- Consumes: from `@jeeta/contracts` (plan 01a) `AdbPort`, `AdbCall`, `AdbResult`, `AdbErrorCode`, `AdbDeviceEntry`, `LeaseGuard`, `READ_ONLY_ADB_COMMANDS`, `DeviceMode`, `DeviceState`, `AppError`, `Actor`; from `@jeeta/persistence` (plan 01b, contracts §3.4) `TxHandle`, `DedupeKey`; from `@jeeta/kernel` (plan 01a) `Result`, `ok`; from `@jeeta/test-kit` (contracts §3.8) `describeRepositoryContract<P>(name, { memory: () => Promise<P>; postgres?: () => Promise<{ subject: P; dispose(): Promise<void> }> }, cases: (subject: () => P) => void): void`.
- Produces: the port interfaces exactly as contracts §6.5(e) plus Contract additions C2–C4 — `RiskGatePort { accepted(): boolean | null; lastReadAgeMs(): number | null }`; `DeviceRecord`; `DeviceRepository { get, findBySerial, list, insertSeen, setMode, recordState }`; `DeviceTrackerListener { onDevices(devices), onConnection(connected, error) }`; `DeviceTrackerPort { start(listener), stop(), connected() }`; `HostUnits { restart(unit), restartCount(unit) }`; `HostInspector { listeningTcp(), readText(path), unitActive(unit) }`; `AppiumServerProbe { status(timeoutMs) }`; `LogPort { info, warn, error }`; `UseCaseContext`; fakes `InMemoryDeviceRepository` (with `down: boolean`), `FakeHostInspector` (`listening`, `files`, `firewallActive`), `FakeHostUnits` (`counts`, `restarted`), `FakeAppium` (`up`), `FakeDeviceTracker` (`connect(devices)`, `push(devices)`, `disconnect()`), `SHIPPED_NFT_RULE`; `deviceRepositoryCases(subject)` and `interface DeviceRepoSubject { repo: DeviceRepository; tx<T>(fn: (tx: TxHandle) => Promise<T>): Promise<T> }`.

`application/` imports only `@jeeta/kernel`, `@jeeta/contracts`, `@jeeta/bus`, `@jeeta/persistence` and its own
layers (spec §13.2 rule 1). `LogPort` is the slice of `@jeeta/platform`'s `Logger` the core may call: the platform
package is for adapters and composition only.

- [ ] **Step 1: Write the failing test**

`v2/services/phone/test/contracts/device-repository.contract.ts`:

```ts
// v2/services/phone/test/contracts/device-repository.contract.ts
import type { TxHandle } from '@jeeta/persistence';
import type { DeviceRepository } from '../../src/application/ports/device.repository.port';

/** One contract suite for DeviceRepository, run against the in-memory fake and Postgres (spec §13.1). */
export interface DeviceRepoSubject { repo: DeviceRepository; tx: <T>(fn: (tx: TxHandle) => Promise<T>) => Promise<T> }

const seen = (tenantId: string, id: string, serial: string, firstSeenAt: string) => ({
  id, tenantId, serial, model: 'Test Phone', androidVersion: '16', label: 'Test Phone', lastState: 'ready' as const,
  lastStateAt: new Date(firstSeenAt), firstSeenAt: new Date(firstSeenAt),
});

export function deviceRepositoryCases(subject: () => DeviceRepoSubject): void {
  it('inserts a device once per (tenant, serial); a new row starts PAUSED (D185)', async () => {
    const { repo, tx } = subject();
    const t = '01900000-0000-7000-8000-00000000c001';
    expect(await tx((h) => repo.insertSeen(h, seen(t, '01900000-0000-7000-8000-00000000d001', 'SER-1', '2026-10-01T10:00:00.000Z')))).toBe('inserted');
    expect(await tx((h) => repo.insertSeen(h, seen(t, '01900000-0000-7000-8000-00000000d002', 'SER-1', '2026-10-01T11:00:00.000Z')))).toBe('exists');
    const row = await repo.findBySerial(t, 'SER-1');
    expect(row).toMatchObject({ id: '01900000-0000-7000-8000-00000000d001', mode: 'PAUSED', lastState: 'ready', modeChangedAt: null, model: 'Test Phone' });
    expect(row?.firstSeenAt.toISOString()).toBe('2026-10-01T10:00:00.000Z');
  });

  it('lists the tenant\'s devices oldest first and never another tenant\'s', async () => {
    const { repo, tx } = subject();
    const t = '01900000-0000-7000-8000-00000000c002';
    await tx((h) => repo.insertSeen(h, seen(t, '01900000-0000-7000-8000-00000000d011', 'SER-NEW', '2026-10-02T10:00:00.000Z')));
    await tx((h) => repo.insertSeen(h, seen(t, '01900000-0000-7000-8000-00000000d012', 'SER-OLD', '2026-01-02T10:00:00.000Z')));
    await tx((h) => repo.insertSeen(h, seen('01900000-0000-7000-8000-00000000c099', '01900000-0000-7000-8000-00000000d013', 'SER-X', '2025-01-01T00:00:00.000Z')));
    expect((await repo.list(t)).map((d) => d.serial)).toEqual(['SER-OLD', 'SER-NEW']);
    expect(await repo.get(t, '01900000-0000-7000-8000-00000000d013')).toBeNull();
  });

  it('records state and mode changes on the tenant\'s row only', async () => {
    const { repo, tx } = subject();
    const t = '01900000-0000-7000-8000-00000000c003';
    const id = '01900000-0000-7000-8000-00000000d021';
    await tx((h) => repo.insertSeen(h, seen(t, id, 'SER-3', '2026-10-01T10:00:00.000Z')));
    await tx((h) => repo.recordState(h, t, id, 'absent', new Date('2026-10-01T10:05:00.000Z')));
    expect(await tx((h) => repo.setMode(h, t, id, 'AUTO', 'operator-1', new Date('2026-10-01T10:06:00.000Z')))).toBe(true);
    expect(await tx((h) => repo.setMode(h, '01900000-0000-7000-8000-00000000c098', id, 'PAUSED', 'x', new Date()))).toBe(false);
    expect(await repo.get(t, id)).toMatchObject({ lastState: 'absent', mode: 'AUTO', modeChangedBy: 'operator-1' });
  });
}
```

`v2/services/phone/test/contracts/device-repository.memory.spec.ts`:

```ts
// v2/services/phone/test/contracts/device-repository.memory.spec.ts
import type { TxHandle } from '@jeeta/persistence';
import { describeRepositoryContract } from '@jeeta/test-kit';
import { InMemoryDeviceRepository } from '../fakes/in-memory-device.repository.fake';
import { deviceRepositoryCases, type DeviceRepoSubject } from './device-repository.contract';

describeRepositoryContract<DeviceRepoSubject>('DeviceRepository', {
  memory: () => Promise.resolve({ repo: new InMemoryDeviceRepository(), tx: (fn) => fn({} as TxHandle) }),
}, deviceRepositoryCases);
```

- [ ] **Step 2: Run it and see it fail**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs test/contracts/device-repository.memory.spec.ts`
Expected: FAIL with `Cannot find module '../fakes/in-memory-device.repository.fake' from 'test/contracts/device-repository.memory.spec.ts'`.

- [ ] **Step 3: Implement**

The device ports are shared with `@jeeta/test-kit` and live in `@jeeta/contracts` (D28); the service re-exports
them:

`v2/services/phone/src/application/ports/adb.port.ts`:

```ts
// v2/services/phone/src/application/ports/adb.port.ts
// The device ports live in @jeeta/contracts (D28: shared with @jeeta/test-kit); the service re-exports them.
export type { AdbPort, AdbCall, AdbResult, AdbErrorCode, AdbDeviceEntry, LeaseGuard } from '@jeeta/contracts';
export { READ_ONLY_ADB_COMMANDS } from '@jeeta/contracts';
```

`v2/services/phone/src/application/ports/device.repository.port.ts`:

```ts
// v2/services/phone/src/application/ports/device.repository.port.ts
import type { TxHandle } from '@jeeta/persistence';
import type { DeviceMode, DeviceState } from '@jeeta/contracts';

/** contracts §6.5(e) device.repository.port.ts, plus `list` (Contract addition of plan 05: the active device is the
 *  oldest known row when PHONE_DEVICE_SERIAL is unset). */
export interface DeviceRecord {
  id: string; tenantId: string; serial: string; model: string | null; androidVersion: string | null; label: string;
  mode: DeviceMode; modeChangedAt: Date | null; modeChangedBy: string | null; lastState: DeviceState; lastStateAt: Date | null; firstSeenAt: Date;
}
export interface DeviceRepository {
  get(tenantId: string, id: string): Promise<DeviceRecord | null>;
  findBySerial(tenantId: string, serial: string): Promise<DeviceRecord | null>;
  /** Every device row of the tenant, oldest firstSeenAt first. */
  list(tenantId: string): Promise<DeviceRecord[]>;
  insertSeen(tx: TxHandle, d: Omit<DeviceRecord, 'mode' | 'modeChangedAt' | 'modeChangedBy'>): Promise<'inserted' | 'exists'>;
  setMode(tx: TxHandle, tenantId: string, id: string, mode: DeviceMode, by: string, at: Date): Promise<boolean>;
  recordState(tx: TxHandle, tenantId: string, id: string, state: DeviceState, at: Date): Promise<void>;
}
```

`v2/services/phone/src/application/ports/device-tracker.port.ts`:

```ts
// v2/services/phone/src/application/ports/device-tracker.port.ts
import type { AdbDeviceEntry } from '@jeeta/contracts';

/** Spec §9.1 K1 "adb'de cihaz durumu (telefon servisi `track-devices` olayından öğrenir)": the adb server pushes the
 *  device list on every change (host:track-devices). Contract addition of plan 05. The adapter reconnects by itself
 *  with back-off (spec §9.5 L0) and reports every connect / disconnect. */
export interface DeviceTrackerListener {
  onDevices(devices: ReadonlyArray<AdbDeviceEntry>): void;
  onConnection(connected: boolean, error: string | null): void;
}
export interface DeviceTrackerPort {
  start(listener: DeviceTrackerListener): void;
  stop(): Promise<void>;
  connected(): boolean;
}
```

`v2/services/phone/src/application/ports/risk-gate.port.ts`:

```ts
// v2/services/phone/src/application/ports/risk-gate.port.ts
/** contracts §6.5(e) risk-gate.port.ts — KV v2-control/metaRiskAccepted, polled every 5 s; memory only. */
export interface RiskGatePort {
  /** true iff the key exists; null until the first successful read (treated as closed). */
  accepted(): boolean | null;
  lastReadAgeMs(): number | null;
}
```

`v2/services/phone/src/application/ports/host-units.port.ts`:

```ts
// v2/services/phone/src/application/ports/host-units.port.ts
import type { Result } from '@jeeta/kernel';
import type { AppError } from '@jeeta/contracts';

/** contracts §6.5(e) host-units.port.ts (systemctl through the polkit rule of §6.5(i)). Plan 05 uses restartCount
 *  (heartbeat metrics systemdRestarts.adb / .appium); restart is the recovery ladder's (plans 14, 11). */
export interface HostUnits {
  restart(unit: 'jeeta-adb' | 'jeeta-appium'): Promise<Result<void, AppError>>;
  /** `systemctl show -p NRestarts --value <unit>`; null when unreadable. */
  restartCount(unit: 'jeeta-adb' | 'jeeta-appium'): Promise<number | null>;
}
```

`v2/services/phone/src/application/ports/host-inspector.port.ts`:

```ts
// v2/services/phone/src/application/ports/host-inspector.port.ts
/** The doctor's host-side reads (contracts §6.5(i) rows adb-localhost-only, firewall-rule). Contract addition of
 *  plan 05: all unprivileged (the doctor and the service run as `jeeta-phone`; `nft list ruleset` needs root). */
export interface HostInspector {
  /** `ss -Hltn`: every listening TCP endpoint; null when ss could not run. */
  listeningTcp(): Promise<ReadonlyArray<{ address: string; port: number }> | null>;
  /** File content, or null when missing or unreadable. */
  readText(path: string): Promise<string | null>;
  /** `systemctl is-active <unit>` prints "active". */
  unitActive(unit: string): Promise<boolean>;
}
```

`v2/services/phone/src/application/ports/appium-server.port.ts`:

```ts
// v2/services/phone/src/application/ports/appium-server.port.ts
/** contracts §6.5(e) appium-server.port.ts. */
export interface AppiumServerProbe { status(timeoutMs: number): Promise<{ up: boolean; latencyMs: number | null }> }
```

`v2/services/phone/src/application/ports/log.port.ts`:

```ts
// v2/services/phone/src/application/ports/log.port.ts
/** The slice of @jeeta/platform's Logger the application layer may call (the platform package itself is for
 *  composition and adapters only, contracts §3). A platform Logger satisfies it structurally. */
export interface LogPort {
  info(msg: string, fields?: Record<string, unknown>): void;
  warn(msg: string, fields?: Record<string, unknown>): void;
  error(msg: string, fields?: Record<string, unknown>): void;
}
```

`v2/services/phone/src/application/use-case-context.ts`:

```ts
// v2/services/phone/src/application/use-case-context.ts
import type { Actor } from '@jeeta/contracts';
import type { DedupeKey } from '@jeeta/persistence';

/** contracts §9.3 "Use-case context type". */
export interface UseCaseContext { tenantId: string; actor: Actor; correlationId: string; causationId: string | null; dedupe?: DedupeKey }
```

`v2/services/phone/test/fakes/in-memory-device.repository.fake.ts`:

```ts
// v2/services/phone/test/fakes/in-memory-device.repository.fake.ts
import type { TxHandle } from '@jeeta/persistence';
import type { DeviceMode, DeviceState } from '@jeeta/contracts';
import type { DeviceRecord, DeviceRepository } from '../../src/application/ports/device.repository.port';

/** InMemoryDeviceRepository: the same semantics as PgDeviceRepository (one contract suite runs against both). */
export class InMemoryDeviceRepository implements DeviceRepository {
  private readonly rows = new Map<string, DeviceRecord>();
  /** Set to make every call reject (the database is down). */
  down = false;

  private check(): void {
    if (this.down) throw new Error('database unavailable');
  }

  get(tenantId: string, id: string): Promise<DeviceRecord | null> {
    this.check();
    const r = this.rows.get(id);
    return Promise.resolve(r && r.tenantId === tenantId ? { ...r } : null);
  }

  findBySerial(tenantId: string, serial: string): Promise<DeviceRecord | null> {
    this.check();
    const r = [...this.rows.values()].find((d) => d.tenantId === tenantId && d.serial === serial);
    return Promise.resolve(r ? { ...r } : null);
  }

  list(tenantId: string): Promise<DeviceRecord[]> {
    this.check();
    return Promise.resolve([...this.rows.values()].filter((d) => d.tenantId === tenantId)
      .sort((a, b) => a.firstSeenAt.getTime() - b.firstSeenAt.getTime() || (a.id < b.id ? -1 : 1)).map((d) => ({ ...d })));
  }

  insertSeen(_tx: TxHandle, d: Omit<DeviceRecord, 'mode' | 'modeChangedAt' | 'modeChangedBy'>): Promise<'inserted' | 'exists'> {
    this.check();
    if ([...this.rows.values()].some((r) => r.tenantId === d.tenantId && r.serial === d.serial)) return Promise.resolve('exists');
    this.rows.set(d.id, { ...d, mode: 'PAUSED', modeChangedAt: null, modeChangedBy: null });
    return Promise.resolve('inserted');
  }

  setMode(_tx: TxHandle, tenantId: string, id: string, mode: DeviceMode, by: string, at: Date): Promise<boolean> {
    this.check();
    const r = this.rows.get(id);
    if (!r || r.tenantId !== tenantId) return Promise.resolve(false);
    this.rows.set(id, { ...r, mode, modeChangedBy: by, modeChangedAt: at });
    return Promise.resolve(true);
  }

  recordState(_tx: TxHandle, tenantId: string, id: string, state: DeviceState, at: Date): Promise<void> {
    this.check();
    const r = this.rows.get(id);
    if (r && r.tenantId === tenantId) this.rows.set(id, { ...r, lastState: state, lastStateAt: at });
    return Promise.resolve();
  }
}
```

`v2/services/phone/test/fakes/fake-host.fake.ts`:

```ts
// v2/services/phone/test/fakes/fake-host.fake.ts
import { ok, type Result } from '@jeeta/kernel';
import type { AdbDeviceEntry, AppError } from '@jeeta/contracts';
import type { AppiumServerProbe } from '../../src/application/ports/appium-server.port';
import type { DeviceTrackerListener, DeviceTrackerPort } from '../../src/application/ports/device-tracker.port';
import type { HostInspector } from '../../src/application/ports/host-inspector.port';
import type { HostUnits } from '../../src/application/ports/host-units.port';

export const SHIPPED_NFT_RULE = 'table inet jeeta_phone {\n  chain output {\n    oifname "lo" tcp dport { 5037, 4723 } meta skuid != "jeeta-phone" reject with tcp reset\n  }\n}\n';

export class FakeHostInspector implements HostInspector {
  listening: Array<{ address: string; port: number }> | null = [{ address: '127.0.0.1', port: 5037 }];
  files = new Map<string, string>([
    ['/etc/nftables.d/jeeta-phone.nft', SHIPPED_NFT_RULE],
  ]);
  firewallActive = true;
  listeningTcp(): Promise<ReadonlyArray<{ address: string; port: number }> | null> { return Promise.resolve(this.listening); }
  readText(path: string): Promise<string | null> { return Promise.resolve(this.files.get(path) ?? null); }
  unitActive(unit: string): Promise<boolean> { return Promise.resolve(unit === 'jeeta-phone-firewall.service' && this.firewallActive); }
}

export class FakeHostUnits implements HostUnits {
  counts: Record<'jeeta-adb' | 'jeeta-appium', number | null> = { 'jeeta-adb': 0, 'jeeta-appium': 0 };
  restarted: string[] = [];
  restart(unit: 'jeeta-adb' | 'jeeta-appium'): Promise<Result<void, AppError>> { this.restarted.push(unit); return Promise.resolve(ok(undefined)); }
  restartCount(unit: 'jeeta-adb' | 'jeeta-appium'): Promise<number | null> { return Promise.resolve(this.counts[unit]); }
}

export class FakeAppium implements AppiumServerProbe {
  up = true;
  status(): Promise<{ up: boolean; latencyMs: number | null }> { return Promise.resolve({ up: this.up, latencyMs: this.up ? 3 : null }); }
}

/** DeviceTrackerPort double: the test pushes device lists and connection changes. */
export class FakeDeviceTracker implements DeviceTrackerPort {
  private listener: DeviceTrackerListener | null = null;
  private isConnected = false;
  start(listener: DeviceTrackerListener): void { this.listener = listener; }
  stop(): Promise<void> { this.listener = null; return Promise.resolve(); }
  connected(): boolean { return this.isConnected; }
  connect(devices: AdbDeviceEntry[]): void { this.isConnected = true; this.listener?.onConnection(true, null); this.listener?.onDevices(devices); }
  push(devices: AdbDeviceEntry[]): void { this.listener?.onDevices(devices); }
  disconnect(): void { this.isConnected = false; this.listener?.onConnection(false, 'closed'); }
}
```

- [ ] **Step 4: Run it and see it pass**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs test/contracts/device-repository.memory.spec.ts && pnpm exec tsc -b services/phone`
Expected: `Tests: 3 passed, 3 total`; `tsc -b` silent.

- [ ] **Step 5: Commit**

```bash
git add v2/services/phone/src/application/ports v2/services/phone/src/application/use-case-context.ts \
  v2/services/phone/test/fakes/in-memory-device.repository.fake.ts v2/services/phone/test/fakes/fake-host.fake.ts \
  v2/services/phone/test/contracts/device-repository.contract.ts v2/services/phone/test/contracts/device-repository.memory.spec.ts \
  && git commit -m "feat(v2-phone): add the phone ports, their fakes and the device repository contract suite"
```

### Task 7: The doctor checks as data, operator attestations and their repository contract

**Files:**
- Create: `v2/services/phone/src/domain/doctor/doctor-checks.ts`, `v2/services/phone/src/domain/doctor/attestation.ts`
- Create: `v2/services/phone/src/application/ports/doctor-attestation.repository.port.ts`
- Create: `v2/services/phone/test/fakes/in-memory-doctor-attestation.repository.fake.ts`, `v2/services/phone/test/contracts/doctor-attestation.contract.ts`
- Test: `v2/services/phone/src/domain/doctor/doctor-checks.spec.ts`, `v2/services/phone/test/contracts/doctor-attestation.memory.spec.ts`

**Interfaces:**
- Consumes: `PHONE_PACKAGES`, `READ_ONLY_ADB_COMMANDS` from `@jeeta/contracts` (plan 01a); `AuditEntry`, `InMemoryAuditLog`, `TxHandle` from `@jeeta/persistence` (plan 01b, contracts §3.4); `describeRepositoryContract` (Task 6); `SHIPPED_NFT_RULE` from `test/fakes/fake-host.fake.ts` (Task 6).
- Produces: `ADBKEYBOARD_IME`, `BUSINESS_PACKAGES`, `ADB_SERVER_PORT`, `NFT_RULE_PATH`, `FIREWALL_UNIT`, `type AdbDoctorCheckId`, `type HostDoctorCheckId`, `ATTESTED_CHECK_IDS`, `type AttestedCheckId`, `type DoctorCheckId`, `interface CheckOutcome { ok: boolean; observed: string }`, `interface AdbDoctorCheck { id; expected; reads; evaluate(outputs); fixes }`, `ADB_DOCTOR_CHECKS`, `evaluateAdbLocalhostOnly(listening): CheckOutcome`, `evaluateFirewallRule(input: { unitActive: boolean; ruleFile: string | null }): CheckOutcome`, `ATTESTATION_QUESTIONS`; `type AttestationAnswer = 'yes' | 'no'`, `interface Attestation { check: AttestedCheckId; answer: AttestationAnswer; at: Date }`, `attestationStatus(latest: ReadonlyMap<string, Attestation>, nowMs: number, maxAgeMs: number): { due: AttestedCheckId[]; answeredNo: AttestedCheckId[] }`, `isAttestedCheckId(value: string): value is AttestedCheckId`; `DoctorAttestationRepository { latest(tenantId): Promise<ReadonlyMap<string, Attestation>> }`; fake `InMemoryDoctorAttestationRepository(entries: () => ReadonlyArray<AuditEntry>)`; `doctorAttestationCases`, `interface AttestationSubject`.

`ADB_DOCTOR_CHECKS` is the adb part of contracts §6.5(i) `DOCTOR_CHECKS` as data: every read is a read-only argv
(its first words are a `READ_ONLY_ADB_COMMANDS` entry, so it runs without a lease guard) and every fix is not.
`notifications-on` reads the **redacted** dump (Contract addition C9) — only the `AppSettings:` line, never a
notification's text. `firewall-rule` is read without root (C13). Attestations are `audit_log` rows
`DOCTOR_ATTESTED` (contracts §6.5(i)); a `no` counts as drift until a later `yes`, and an item is due when its newest
answer is missing or older than 90 days.

- [ ] **Step 1: Write the failing tests**

`v2/services/phone/src/domain/doctor/doctor-checks.spec.ts`:

```ts
// v2/services/phone/src/domain/doctor/doctor-checks.spec.ts
import { PHONE_LIMITS, READ_ONLY_ADB_COMMANDS } from '@jeeta/contracts';
import { SHIPPED_NFT_RULE } from '../../../test/fakes/fake-host.fake';
import { attestationStatus } from './attestation';
import { ADB_DOCTOR_CHECKS, ADBKEYBOARD_IME, ATTESTED_CHECK_IDS, evaluateAdbLocalhostOnly, evaluateFirewallRule } from './doctor-checks';

const check = (id: string) => {
  const c = ADB_DOCTOR_CHECKS.find((x) => x.id === id);
  if (!c) throw new Error(`no check ${id}`);
  return c;
};
const readOnly = (args: readonly string[]): boolean => READ_ONLY_ADB_COMMANDS.some((e) => e.split(' ').every((w, i) => args[i] === w));

describe('DOCTOR_CHECKS (contracts §6.5(i))', () => {
  it('has every adb row of the table, each read is read-only and each fix is not', () => {
    expect(ADB_DOCTOR_CHECKS.map((c) => c.id)).toEqual([
      'adb-auth-persistent', 'no-lock-screen', 'locale-en', 'ota-auto-update-off', 'screen-timeout-60s', 'stay-awake-off',
      'animations-off', 'heads-up-off', 'apps-installed', 'adbkeyboard-ready', 'notifications-on',
    ]);
    for (const c of ADB_DOCTOR_CHECKS) {
      for (const r of c.reads) expect(readOnly(r)).toBe(true);
      for (const f of c.fixes) expect(readOnly(f)).toBe(false);
    }
  });
  it('settings: exact value, "null" is drift', () => {
    expect(check('adb-auth-persistent').evaluate(['0'])).toEqual({ ok: true, observed: '0' });
    expect(check('adb-auth-persistent').evaluate(['null']).ok).toBe(false);
    expect(check('screen-timeout-60s').evaluate(['2147483647']).ok).toBe(false);
    expect(check('screen-timeout-60s').fixes).toEqual([['settings', 'put', 'system', 'screen_off_timeout', '60000']]);
  });
  it('animations accept 0 and 0.0 for all three scales', () => {
    expect(check('animations-off').evaluate(['0', '0.0', '0']).ok).toBe(true);
    expect(check('animations-off').evaluate(['1.0', '0', '0']).ok).toBe(false);
  });
  it('lock screen and locale', () => {
    expect(check('no-lock-screen').evaluate(['true']).ok).toBe(true);
    expect(check('no-lock-screen').evaluate(['false']).ok).toBe(false);
    expect(check('locale-en').evaluate(['en-US']).ok).toBe(true);
    expect(check('locale-en').evaluate(['']).observed).toBe('(unset)');
    expect(check('locale-en').evaluate(['tr-TR']).ok).toBe(false);
  });
  it('apps-installed names the missing packages', () => {
    const all = 'package:com.whatsapp.w4b\npackage:com.whatsapp\npackage:com.instagram.android\npackage:com.instagram.lite\npackage:com.android.settings';
    expect(check('apps-installed').evaluate([all])).toEqual({ ok: true, observed: 'all four' });
    expect(check('apps-installed').evaluate(['package:com.whatsapp\npackage:com.whatsapp.w4b'])).toEqual({ ok: false, observed: 'missing com.instagram.android,com.instagram.lite' });
  });
  it('ADBKeyboard must be enabled and not the default keyboard', () => {
    expect(check('adbkeyboard-ready').evaluate([`com.example.ime/.Latin\n${ADBKEYBOARD_IME}`, 'com.example.ime/.Latin']).ok).toBe(true);
    expect(check('adbkeyboard-ready').evaluate([ADBKEYBOARD_IME, ADBKEYBOARD_IME]).ok).toBe(false);
    expect(check('adbkeyboard-ready').evaluate(['com.example.ime/.Latin', 'com.example.ime/.Latin']).ok).toBe(false);
  });
  it('notifications-on reads the redacted AppSettings line of each business app', () => {
    const on = (pkg: string): string => `Current Notification Manager state (filtered to '${pkg}'):\n    AppSettings: ${pkg} (10123) importance=DEFAULT userSet=true\n`;
    const blocked = (pkg: string): string => `Current Notification Manager state:\n    AppSettings: ${pkg} (10124) importance=NONE userSet=true\n`;
    expect(check('notifications-on').evaluate([on('com.whatsapp.w4b'), on('com.instagram.android')]).ok).toBe(true);
    expect(check('notifications-on').evaluate([blocked('com.whatsapp.w4b'), on('com.instagram.android')])).toEqual({ ok: false, observed: 'com.whatsapp.w4b=blocked,com.instagram.android=on' });
    expect(check('notifications-on').evaluate(['Current Notification Manager state:\n', on('com.instagram.android')]).observed).toContain('com.whatsapp.w4b=no-settings');
    // the package filter is a substring match: com.whatsapp's line must not stand in for com.whatsapp.w4b
    expect(check('notifications-on').evaluate([on('com.whatsapp'), on('com.instagram.android')]).ok).toBe(false);
  });
});

describe('host checks', () => {
  it('adb listens on loopback only', () => {
    expect(evaluateAdbLocalhostOnly([{ address: '127.0.0.1', port: 5037 }, { address: '[::1]', port: 5037 }, { address: '0.0.0.0', port: 22 }]).ok).toBe(true);
    expect(evaluateAdbLocalhostOnly([{ address: '0.0.0.0', port: 5037 }])).toEqual({ ok: false, observed: '0.0.0.0' });
    expect(evaluateAdbLocalhostOnly([]).observed).toBe('5037 not listening');
  });
  it('the firewall rule is installed and loaded by its own unit', () => {
    expect(evaluateFirewallRule({ unitActive: true, ruleFile: SHIPPED_NFT_RULE }).ok).toBe(true);
    expect(evaluateFirewallRule({ unitActive: false, ruleFile: SHIPPED_NFT_RULE }).observed).toContain('jeeta-phone-firewall.service not active');
    expect(evaluateFirewallRule({ unitActive: true, ruleFile: null }).ok).toBe(false);
    expect(evaluateFirewallRule({ unitActive: true, ruleFile: 'table inet filter {}' }).observed).toContain('not the shipped rule');
  });
});

describe('attestations (spec §12.3, D244)', () => {
  const day = 86_400_000;
  const now = Date.parse('2026-10-02T12:00:00.000Z');
  it('every item is due when never asked; a fresh yes is not; a no is drift', () => {
    expect(attestationStatus(new Map(), now, PHONE_LIMITS.attestationMaxAgeMs).due).toEqual([...ATTESTED_CHECK_IDS]);
    const latest = new Map([
      ['charge-limit-80', { check: 'charge-limit-80' as const, answer: 'yes' as const, at: new Date(now - 10 * day) }],
      ['sim-lock', { check: 'sim-lock' as const, answer: 'no' as const, at: new Date(now - day) }],
      ['luks-tpm', { check: 'luks-tpm' as const, answer: 'yes' as const, at: new Date(now - 91 * day) }],
    ]);
    const s = attestationStatus(latest, now, PHONE_LIMITS.attestationMaxAgeMs);
    expect(s.due).not.toContain('charge-limit-80');
    expect(s.due).toContain('luks-tpm');
    expect(s.answeredNo).toEqual(['sim-lock']);
  });
});
```

`v2/services/phone/test/contracts/doctor-attestation.contract.ts`:

```ts
// v2/services/phone/test/contracts/doctor-attestation.contract.ts
import type { AuditEntry } from '@jeeta/persistence';
import type { DoctorAttestationRepository } from '../../src/application/ports/doctor-attestation.repository.port';

export interface AttestationSubject { repo: DoctorAttestationRepository; append: (entry: AuditEntry) => Promise<void> }

const entry = (tenantId: string, id: string, check: string, answer: string, at: string): AuditEntry => ({
  id, tenantId, at: new Date(at), actor: { kind: 'system', id: 'phone:cli' }, action: 'DOCTOR_ATTESTED',
  targetKind: 'doctor-item', targetId: check, correlationId: null, detail: { check, answer },
});

export function doctorAttestationCases(subject: () => AttestationSubject): void {
  it('returns the newest answer per item, of this tenant, ignoring unknown items and answers', async () => {
    const { repo, append } = subject();
    const t = '01900000-0000-7000-8000-00000000c011';
    await append(entry(t, '01900000-0000-7000-8000-00000000e001', 'sim-lock', 'no', '2026-09-01T10:00:00.000Z'));
    await append(entry(t, '01900000-0000-7000-8000-00000000e002', 'sim-lock', 'yes', '2026-09-20T10:00:00.000Z'));
    // a newer row with an invalid answer never hides the valid one before it
    await append(entry(t, '01900000-0000-7000-8000-00000000e007', 'sim-lock', 'maybe', '2026-09-25T10:00:00.000Z'));
    await append(entry(t, '01900000-0000-7000-8000-00000000e003', 'luks-tpm', 'no', '2026-09-21T10:00:00.000Z'));
    await append(entry(t, '01900000-0000-7000-8000-00000000e004', 'not-an-item', 'yes', '2026-09-21T10:00:00.000Z'));
    await append(entry(t, '01900000-0000-7000-8000-00000000e005', 'charge-limit-80', 'maybe', '2026-09-21T10:00:00.000Z'));
    await append(entry('01900000-0000-7000-8000-00000000c012', '01900000-0000-7000-8000-00000000e006', 'find-my-device', 'yes', '2026-09-21T10:00:00.000Z'));
    const latest = await repo.latest(t);
    expect([...latest.keys()].sort()).toEqual(['luks-tpm', 'sim-lock']);
    expect(latest.get('sim-lock')).toEqual({ check: 'sim-lock', answer: 'yes', at: new Date('2026-09-20T10:00:00.000Z') });
  });
}
```

`v2/services/phone/test/contracts/doctor-attestation.memory.spec.ts`:

```ts
// v2/services/phone/test/contracts/doctor-attestation.memory.spec.ts
import type { TxHandle } from '@jeeta/persistence';
import { InMemoryAuditLog } from '@jeeta/persistence';
import { describeRepositoryContract } from '@jeeta/test-kit';
import { InMemoryDoctorAttestationRepository } from '../fakes/in-memory-doctor-attestation.repository.fake';
import { doctorAttestationCases, type AttestationSubject } from './doctor-attestation.contract';

describeRepositoryContract<AttestationSubject>('DoctorAttestationRepository', {
  memory: () => {
    const audit = new InMemoryAuditLog();
    return Promise.resolve({ repo: new InMemoryDoctorAttestationRepository(() => audit.entries()), append: (e) => audit.append({} as TxHandle, e) });
  },
}, doctorAttestationCases);
```

- [ ] **Step 2: Run them and see them fail**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/domain/doctor test/contracts/doctor-attestation.memory.spec.ts`
Expected: FAIL, two suites, with `Cannot find module './attestation' from 'src/domain/doctor/doctor-checks.spec.ts'` and `Cannot find module '../fakes/in-memory-doctor-attestation.repository.fake'`.

- [ ] **Step 3: Implement**

`v2/services/phone/src/domain/doctor/doctor-checks.ts`:

```ts
// v2/services/phone/src/domain/doctor/doctor-checks.ts
import { PHONE_PACKAGES } from '@jeeta/contracts';

/** contracts §6.5(i) DOCTOR_CHECKS (spec §12.3, §10.5) as data. Every `reads` entry is a read-only argv (first
 *  word in READ_ONLY_ADB_COMMANDS, so it runs without a lease guard); every `fixes` entry mutates the device. */
export const ADBKEYBOARD_IME = 'com.android.adbkeyboard/.AdbIME';
export const BUSINESS_PACKAGES = ['com.whatsapp.w4b', 'com.instagram.android'] as const;
export const ADB_SERVER_PORT = 5037;
export const NFT_RULE_PATH = '/etc/nftables.d/jeeta-phone.nft';
export const FIREWALL_UNIT = 'jeeta-phone-firewall.service';

export type AdbDoctorCheckId =
  | 'adb-auth-persistent' | 'no-lock-screen' | 'locale-en' | 'ota-auto-update-off' | 'screen-timeout-60s'
  | 'stay-awake-off' | 'animations-off' | 'heads-up-off' | 'apps-installed' | 'adbkeyboard-ready' | 'notifications-on';
export type HostDoctorCheckId = 'adb-localhost-only' | 'firewall-rule';
export const ATTESTED_CHECK_IDS = [
  'charge-limit-80', 'play-auto-update-off', 'wa-business-auto-messages-off', 'wa-two-step-pin', 'ig-2fa-offdevice',
  'sim-lock', 'find-my-device', 'luks-tpm',
] as const;
export type AttestedCheckId = (typeof ATTESTED_CHECK_IDS)[number];
export type DoctorCheckId = AdbDoctorCheckId | HostDoctorCheckId | AttestedCheckId;

export interface CheckOutcome { ok: boolean; observed: string }
export interface AdbDoctorCheck {
  id: AdbDoctorCheckId;
  expected: string;
  reads: ReadonlyArray<readonly string[]>;
  /** outputs[i] = trimmed stdout of reads[i]. */
  evaluate(outputs: readonly string[]): CheckOutcome;
  fixes: ReadonlyArray<readonly string[]>;
}

function setting(id: AdbDoctorCheckId, namespace: 'global' | 'system' | 'secure', key: string, expected: string): AdbDoctorCheck {
  return {
    id, expected: `${namespace} ${key} = ${expected}`,
    reads: [['settings', 'get', namespace, key]],
    evaluate: ([value = '']) => ({ ok: value === expected, observed: value }),
    fixes: [['settings', 'put', namespace, key, expected]],
  };
}
const ANIMATION_KEYS = ['window_animation_scale', 'transition_animation_scale', 'animator_duration_scale'] as const;

function appSettingsLine(dump: string, pkg: string): string | null {
  const escaped = pkg.replace(/\./g, '\\.');
  const m = new RegExp(`^\\s*AppSettings: ${escaped} \\(\\d+\\)(.*)$`, 'm').exec(dump);
  return m ? (m[1] ?? '') : null;
}

export const ADB_DOCTOR_CHECKS: ReadonlyArray<AdbDoctorCheck> = [
  setting('adb-auth-persistent', 'global', 'adb_allowed_connection_time', '0'),
  {
    id: 'no-lock-screen', expected: 'lock screen None',
    reads: [['locksettings', 'get-disabled']],
    evaluate: ([value = '']) => ({ ok: value === 'true', observed: value }),
    fixes: [],
  },
  {
    id: 'locale-en', expected: 'persist.sys.locale starts with "en"',
    reads: [['getprop', 'persist.sys.locale']],
    evaluate: ([value = '']) => ({ ok: value.startsWith('en'), observed: value === '' ? '(unset)' : value }),
    fixes: [],
  },
  setting('ota-auto-update-off', 'global', 'ota_disable_automatic_update', '1'),
  setting('screen-timeout-60s', 'system', 'screen_off_timeout', '60000'),
  setting('stay-awake-off', 'global', 'stay_on_while_plugged_in', '0'),
  {
    id: 'animations-off', expected: 'the three animation scales = 0',
    reads: ANIMATION_KEYS.map((k) => ['settings', 'get', 'global', k]),
    evaluate: (values) => ({ ok: values.length === 3 && values.every((v) => v === '0' || v === '0.0'), observed: values.join(',') }),
    fixes: ANIMATION_KEYS.map((k) => ['settings', 'put', 'global', k, '0']),
  },
  setting('heads-up-off', 'global', 'heads_up_notifications_enabled', '0'),
  {
    id: 'apps-installed', expected: `installed: ${PHONE_PACKAGES.join(', ')}`,
    reads: [['pm', 'list', 'packages', '--user', '0']],
    evaluate: ([listing = '']) => {
      const installed = new Set(listing.split('\n').map((l) => l.trim()).filter((l) => l.startsWith('package:')).map((l) => l.slice(8)));
      const missing = PHONE_PACKAGES.filter((p) => !installed.has(p));
      return { ok: missing.length === 0, observed: missing.length === 0 ? 'all four' : `missing ${missing.join(',')}` };
    },
    fixes: [],
  },
  {
    id: 'adbkeyboard-ready', expected: `${ADBKEYBOARD_IME} enabled, not the default`,
    reads: [['ime', 'list', '-s'], ['settings', 'get', 'secure', 'default_input_method']],
    evaluate: ([enabled = '', current = '']) => {
      const isEnabled = enabled.split('\n').map((l) => l.trim()).includes(ADBKEYBOARD_IME);
      const isDefault = current === ADBKEYBOARD_IME;
      return { ok: isEnabled && !isDefault, observed: `${isEnabled ? 'enabled' : 'not enabled'}, ${isDefault ? 'default' : 'not default'}` };
    },
    // `ime reset` restores the system default keyboard (and disables the others); `ime enable` turns ADBKeyboard on
    // again without selecting it. The APK itself is installed by hand (runbook): if it is missing this stays drift.
    fixes: [['ime', 'reset'], ['ime', 'enable', ADBKEYBOARD_IME]],
  },
  {
    // Redacted dump on purpose (no --noredact): only PreferencesHelper's "AppSettings: <pkg> (<uid>) importance=…"
    // line is needed, never a notification's text (contracts Contract addition of plan 05).
    id: 'notifications-on', expected: 'business apps: importance not NONE',
    reads: BUSINESS_PACKAGES.map((p) => ['dumpsys', 'notification', 'p', p]),
    evaluate: (dumps) => {
      const states = BUSINESS_PACKAGES.map((pkg, i) => {
        const line = appSettingsLine(dumps[i] ?? '', pkg);
        if (line === null) return `${pkg}=no-settings`;
        return /\bimportance=NONE\b/.test(line) ? `${pkg}=blocked` : `${pkg}=on`;
      });
      return { ok: states.every((s) => s.endsWith('=on')), observed: states.join(',') };
    },
    fixes: [],
  },
];

/** `ss -Hltn` local endpoints listening on the adb server port: all must be loopback (spec §10.5, never `-a`). */
export function evaluateAdbLocalhostOnly(listening: ReadonlyArray<{ address: string; port: number }>): CheckOutcome {
  const adb = listening.filter((l) => l.port === ADB_SERVER_PORT).map((l) => l.address);
  if (adb.length === 0) return { ok: false, observed: `${ADB_SERVER_PORT} not listening` };
  const foreign = adb.filter((a) => a !== '127.0.0.1' && a !== '[::1]' && a !== '::1');
  return { ok: foreign.length === 0, observed: adb.join(',') };
}

/** The nftables rule of v2/deploy/host/nftables/jeeta-phone.nft is installed and loaded by its own oneshot unit
 *  jeeta-phone-firewall.service (never by nftables.service, whose `flush ruleset` would also wipe Docker's rules).
 *  Reading the live ruleset needs root and the doctor runs as `jeeta-phone`; the runbook's manual test proves enforcement. */
export function evaluateFirewallRule(input: { unitActive: boolean; ruleFile: string | null }): CheckOutcome {
  const problems: string[] = [];
  if (!input.unitActive) problems.push(`${FIREWALL_UNIT} not active`);
  const rule = input.ruleFile ?? '';
  if (!rule.includes('table inet jeeta_phone') || !rule.includes('meta skuid != "jeeta-phone"') || !/5037/.test(rule) || !/4723/.test(rule)) {
    problems.push(`${NFT_RULE_PATH} missing or not the shipped rule`);
  }
  return { ok: problems.length === 0, observed: problems.length === 0 ? 'installed, loaded' : problems.join('; ') };
}

/** The operator's questions for the items adb cannot read (spec §12.3 "operatör beyanıdır"). */
export const ATTESTATION_QUESTIONS: Readonly<Record<AttestedCheckId, string>> = {
  'charge-limit-80': 'Is the phone\'s charge limit at 80 % turned on (Pixel: Settings > Battery > Battery health > Charging optimization > Limit to 80%)?',
  'play-auto-update-off': 'Is Play Store auto-update off (Play Store > Settings > Network preferences > Auto-update apps > Don\'t auto-update)?',
  'wa-business-auto-messages-off': 'Are WhatsApp Business greeting and away messages turned off (Business tools)?',
  'wa-two-step-pin': 'Is two-step verification (PIN) on for BOTH WhatsApp numbers?',
  'ig-2fa-offdevice': 'Is two-factor authentication on for the Instagram accounts, with an authenticator that is NOT on this phone?',
  'sim-lock': 'Is the operator SIM-swap / number-port lock active for both numbers?',
  'find-my-device': 'Is Find My Device (remote lock and wipe) on, with no work-data account on the phone besides the Play account?',
  'luks-tpm': 'Is the machine\'s disk encrypted with LUKS and unlocked by the TPM at boot?',
};
```

`v2/services/phone/src/domain/doctor/attestation.ts`:

```ts
// v2/services/phone/src/domain/doctor/attestation.ts
import { ATTESTED_CHECK_IDS, type AttestedCheckId } from './doctor-checks';

export type AttestationAnswer = 'yes' | 'no';
export interface Attestation { check: AttestedCheckId; answer: AttestationAnswer; at: Date }

/** Spec §12.3 + D244: an attested item is asked again when its newest answer is missing or older than maxAgeMs
 *  (PHONE_LIMITS.attestationMaxAgeMs, 90 days); a `no` is drift until a later `yes`. Both times are wall-clock
 *  stored timestamps, compared with the wall clock (D158 style). */
export function attestationStatus(latest: ReadonlyMap<string, Attestation>, nowMs: number, maxAgeMs: number):
  { due: AttestedCheckId[]; answeredNo: AttestedCheckId[] } {
  const due: AttestedCheckId[] = [];
  const answeredNo: AttestedCheckId[] = [];
  for (const id of ATTESTED_CHECK_IDS) {
    const a = latest.get(id);
    if (!a || nowMs - a.at.getTime() > maxAgeMs) due.push(id);
    if (a && a.answer === 'no') answeredNo.push(id);
  }
  return { due, answeredNo };
}

export function isAttestedCheckId(value: string): value is AttestedCheckId {
  return (ATTESTED_CHECK_IDS as readonly string[]).includes(value);
}
```

`v2/services/phone/src/application/ports/doctor-attestation.repository.port.ts`:

```ts
// v2/services/phone/src/application/ports/doctor-attestation.repository.port.ts
import type { Attestation } from '../../domain/doctor/attestation';

/** Reads the newest DOCTOR_ATTESTED audit row per item (D244: the answers live in audit_log, written through the
 *  AuditLog port). Contract addition of plan 05. */
export interface DoctorAttestationRepository {
  latest(tenantId: string): Promise<ReadonlyMap<string, Attestation>>;
}
```

`v2/services/phone/test/fakes/in-memory-doctor-attestation.repository.fake.ts`:

```ts
// v2/services/phone/test/fakes/in-memory-doctor-attestation.repository.fake.ts
import type { AuditEntry } from '@jeeta/persistence';
import { isAttestedCheckId, type Attestation } from '../../src/domain/doctor/attestation';
import type { DoctorAttestationRepository } from '../../src/application/ports/doctor-attestation.repository.port';

/** Reads DOCTOR_ATTESTED rows from an entry list (an InMemoryAuditLog's entries()), newest per item. */
export class InMemoryDoctorAttestationRepository implements DoctorAttestationRepository {
  constructor(private readonly entries: () => ReadonlyArray<AuditEntry>) {}

  latest(tenantId: string): Promise<ReadonlyMap<string, Attestation>> {
    const out = new Map<string, Attestation>();
    for (const e of this.entries()) {
      if (e.tenantId !== tenantId || e.action !== 'DOCTOR_ATTESTED' || !e.detail) continue;
      const check = e.detail['check'];
      const answer = e.detail['answer'];
      if (typeof check !== 'string' || !isAttestedCheckId(check) || (answer !== 'yes' && answer !== 'no')) continue;
      const prev = out.get(check);
      if (!prev || prev.at.getTime() <= e.at.getTime()) out.set(check, { check, answer, at: e.at });
    }
    return Promise.resolve(out);
  }
}
```

- [ ] **Step 4: Run them and see them pass**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/domain/doctor test/contracts/doctor-attestation.memory.spec.ts`
Expected: `Tests: 11 passed, 11 total`.

- [ ] **Step 5: Commit**

```bash
git add v2/services/phone/src/domain/doctor v2/services/phone/src/application/ports/doctor-attestation.repository.port.ts \
  v2/services/phone/test/fakes/in-memory-doctor-attestation.repository.fake.ts v2/services/phone/test/contracts/doctor-attestation.contract.ts \
  v2/services/phone/test/contracts/doctor-attestation.memory.spec.ts \
  && git commit -m "feat(v2-phone): describe the doctor checks as data and keep operator attestations in the audit log"
```

### Task 8: Process runner, adb host-protocol client and the `AdbCliAdapter` (v1 lift)

**Files:**
- Create: `v2/services/phone/src/adapters/outbound/adb/process-runner.ts`, `v2/services/phone/src/adapters/outbound/adb/adb-socket.ts`
- Copy: `desktop/src/adb.ts` → `v2/services/phone/src/adapters/outbound/adb/adb-cli.adapter.ts` (then edit — see Step 3)
- Create: `v2/services/phone/test/support/fake-adb-server.ts`
- Test: `v2/services/phone/src/adapters/outbound/adb/process-runner.spec.ts`, `adb-socket.spec.ts`, `adb-cli.adapter.spec.ts` (same directory)

**Interfaces:**
- Consumes: `AdbPort`, `AdbCall`, `AdbResult`, `AdbErrorCode`, `AdbDeviceEntry`, `LeaseGuard`, `READ_ONLY_ADB_COMMANDS` from `@jeeta/contracts` (plan 01a, contracts §6.5(e)); `encodeHostRequest`, `parseHostReplyHead`, `takeFrame`, `parseDeviceList` (Task 4).
- Produces: `interface ProcessResult { exitCode: number | null; stdout: Uint8Array; stderr: string; spawnError: string | null; timedOut: boolean; aborted: boolean; truncated: boolean; durationMs: number }`, `interface RunOptions { timeoutMs: number; signal?: AbortSignal; maxStdoutBytes?: number; cwd?: string; env?: Readonly<Record<string, string>> }`, `interface ProcessRunner { run(bin: string, args: readonly string[], opts: RunOptions): Promise<ProcessResult> }`, `class NodeProcessRunner implements ProcessRunner`; `type HostQueryResult`, `adbHostQuery(port: number, service: string, timeoutMs: number): Promise<HostQueryResult>`, `adbServerPort(serverSocket: string): number`; `COMMAND_WORD_RE`, `interface AdbCliOptions { adbBin; serverSocket; runner; hostQuery? }`, `isReadOnlyArgs(args): boolean`, `classifyAdbStderr(stderr): AdbErrorCode | null`, `class AdbCliAdapter implements AdbPort`; test support `class FakeAdbServer { devices: string; version: string; port: number; start(port?: number): Promise<void>; pushDevices(list: string): void; stop(): Promise<void> }`.

The calling rules are spec §7.5 "adb çağrıları" and Contract addition C1: one `spawn` site (`NodeProcessRunner`, argv
array, `shell: false`, SIGKILL at the timeout or on abort, binary-safe stdout); `-L tcp:127.0.0.1:<port>` so the
client never starts a rival server; the first argument a command word, so text never sits where adb does not
escape it; success only by marker. `serverVersion` and `listDevices` use the host protocol over TCP and spawn
nothing.

- [ ] **Step 1: Write the failing tests**

`v2/services/phone/test/support/fake-adb-server.ts`:

```ts
// v2/services/phone/test/support/fake-adb-server.ts
import { createServer, type Server, type Socket } from 'node:net';
import { encodeHostRequest } from '../../src/domain/device/adb-protocol';

/** A local TCP server speaking the adb host protocol (formats proven against platform-tools 37.0.1). */
export class FakeAdbServer {
  private server: Server | null = null;
  private trackers: Socket[] = [];
  devices = 'SER-A\tdevice\n';
  version = '0029';
  port = 0;

  async start(port = 0): Promise<void> {
    this.server = createServer((socket) => {
      socket.setEncoding('latin1');
      let buf = '';
      socket.on('data', (chunk: string) => {
        buf += chunk;
        if (buf.length < 4) return;
        const len = parseInt(buf.slice(0, 4), 16);
        if (buf.length < 4 + len) return;
        const service = buf.slice(4, 4 + len);
        if (service === 'host:version') socket.end(`OKAY${encodeHostRequest(this.version)}`);
        else if (service === 'host:devices') socket.end(`OKAY${frame(this.devices)}`);
        else if (service === 'host:track-devices') { socket.write(`OKAY${frame(this.devices)}`); this.trackers.push(socket); }
        else socket.end(`FAIL${encodeHostRequest('unknown host service')}`);
      });
      socket.on('error', () => undefined);
    });
    await new Promise<void>((resolve) => this.server?.listen(port, '127.0.0.1', resolve));
    const address = this.server.address();
    this.port = typeof address === 'object' && address ? address.port : 0;
  }

  /** Pushes a new device list to every open track-devices connection. */
  pushDevices(list: string): void {
    this.devices = list;
    for (const s of this.trackers) s.write(frame(list));
  }

  async stop(): Promise<void> {
    for (const s of this.trackers) s.destroy();
    this.trackers = [];
    await new Promise<void>((resolve) => (this.server ? this.server.close(() => resolve()) : resolve()));
    this.server = null;
  }
}
const frame = (payload: string): string => payload.length.toString(16).padStart(4, '0') + payload;
```

`v2/services/phone/src/adapters/outbound/adb/process-runner.spec.ts`:

```ts
// v2/services/phone/src/adapters/outbound/adb/process-runner.spec.ts
import { NodeProcessRunner } from './process-runner';

const runner = new NodeProcessRunner();
const node = process.execPath;

describe('NodeProcessRunner', () => {
  it('passes argv unchanged, with no shell in between', async () => {
    const text = "a;b 'c' $(id) & \"d\" \\e\nf ğüşıöçİ 😀 `uname` | > /x * $HOME %s";
    const r = await runner.run(node, ['-e', 'process.stdout.write(JSON.stringify(process.argv.slice(1)))', text, '--', '-x'], { timeoutMs: 5_000 });
    expect(JSON.parse(new TextDecoder().decode(r.stdout))).toEqual([text, '--', '-x']);
    expect(r.exitCode).toBe(0);
  });
  it('keeps binary stdout byte for byte', async () => {
    const r = await runner.run(node, ['-e', 'process.stdout.write(Buffer.from([0x89,0x50,0x4e,0x47,0,255,10,13]))'], { timeoutMs: 5_000 });
    expect([...r.stdout]).toEqual([0x89, 0x50, 0x4e, 0x47, 0, 255, 10, 13]);
  });
  it('kills at the timeout and says so', async () => {
    const r = await runner.run(node, ['-e', 'setTimeout(() => {}, 60000)'], { timeoutMs: 300 });
    expect(r.timedOut).toBe(true);
    expect(r.durationMs).toBeLessThan(5_000);
  });
  it('kills on abort', async () => {
    const c = new AbortController();
    const p = runner.run(node, ['-e', 'setTimeout(() => {}, 60000)'], { timeoutMs: 10_000, signal: c.signal });
    c.abort();
    expect((await p).aborted).toBe(true);
  });
  it('a missing binary is a spawn error, never a throw', async () => {
    const r = await runner.run('/nonexistent/adb', ['version'], { timeoutMs: 1_000 });
    expect(r.spawnError).toMatch(/ENOENT/);
  });
});
```

`v2/services/phone/src/adapters/outbound/adb/adb-socket.spec.ts`:

```ts
// v2/services/phone/src/adapters/outbound/adb/adb-socket.spec.ts
import { FakeAdbServer } from '../../../../test/support/fake-adb-server';
import { adbHostQuery, adbServerPort } from './adb-socket';

describe('adbHostQuery (host protocol over TCP)', () => {
  const server = new FakeAdbServer();
  beforeAll(() => server.start());
  afterAll(() => server.stop());

  it('host:version and host:devices', async () => {
    expect(await adbHostQuery(server.port, 'host:version', 1_000)).toMatchObject({ ok: true, payload: '0029' });
    expect(await adbHostQuery(server.port, 'host:devices', 1_000)).toMatchObject({ ok: true, payload: 'SER-A\tdevice\n' });
  });
  it('a FAIL answer carries its message', async () => {
    expect(await adbHostQuery(server.port, 'host:nosuch', 1_000)).toMatchObject({ ok: false, code: 'FAILED', message: 'unknown host service' });
  });
  it('a closed port is SERVER_UNREACHABLE, never a started server', async () => {
    const closed = new FakeAdbServer();
    await closed.start();
    const port = closed.port;
    await closed.stop();
    expect(await adbHostQuery(port, 'host:version', 1_000)).toMatchObject({ ok: false, code: 'SERVER_UNREACHABLE' });
  });
  it('parses only tcp:localhost:<port> (spec §10.5: never -a)', () => {
    expect(adbServerPort('tcp:localhost:5037')).toBe(5037);
    expect(() => adbServerPort('tcp:0.0.0.0:5037')).toThrow();
  });
});
```

`v2/services/phone/src/adapters/outbound/adb/adb-cli.adapter.spec.ts`:

```ts
// v2/services/phone/src/adapters/outbound/adb/adb-cli.adapter.spec.ts
import type { LeaseGuard } from '@jeeta/contracts';
import { AdbCliAdapter, classifyAdbStderr, isReadOnlyArgs } from './adb-cli.adapter';
import type { ProcessResult, ProcessRunner, RunOptions } from './process-runner';

class RecordingRunner implements ProcessRunner {
  readonly calls: Array<{ bin: string; args: readonly string[]; opts: RunOptions }> = [];
  constructor(private readonly answer: Partial<ProcessResult> = {}) {}
  run(bin: string, args: readonly string[], opts: RunOptions): Promise<ProcessResult> {
    this.calls.push({ bin, args: [...args], opts });
    return Promise.resolve({ exitCode: 0, stdout: new TextEncoder().encode('ok\n'), stderr: '', spawnError: null, timedOut: false, aborted: false, truncated: false, durationMs: 7, ...this.answer });
  }
}
const adapter = (runner: ProcessRunner) => new AdbCliAdapter({ adbBin: '/opt/jeeta-phone/android-sdk/platform-tools/adb', serverSocket: 'tcp:localhost:5037', runner });
const guard = (current = true): LeaseGuard => ({ token: 't:1', signal: new AbortController().signal, isCurrent: () => current });

describe('AdbCliAdapter.execOut (spec §7.5 "adb çağrıları")', () => {
  it('calls `adb -L tcp:127.0.0.1:<port> -s <serial> exec-out <argv…>` with the text untouched', async () => {
    const runner = new RecordingRunner();
    const text = "a;b 'c' $(id) & \"d\" \\e\nf ğüş 😀";
    await adapter(runner).execOut({ serial: 'SER-A', args: ['printf', '%s', text], timeoutMs: 3_000, successMarker: null }, guard());
    expect(runner.calls[0]?.args).toEqual(['-L', 'tcp:127.0.0.1:5037', '-s', 'SER-A', 'exec-out', 'printf', '%s', text]);
    expect(runner.calls[0]?.args).not.toContain('shell');
  });
  it('refuses a first argument that is not a command word, a NUL, and a mutating call without a guard — without spawning', async () => {
    const runner = new RecordingRunner();
    const a = adapter(runner);
    expect(await a.execOut({ serial: 'S', args: ['printf %s; echo INJECTED'], timeoutMs: 1_000, successMarker: null }, null)).toMatchObject({ ok: false, code: 'SPAWN_FAILED' });
    expect(await a.execOut({ serial: 'S', args: ['dumpsys', 'x\0y'], timeoutMs: 1_000, successMarker: null }, null)).toMatchObject({ ok: false, code: 'SPAWN_FAILED' });
    expect(await a.execOut({ serial: 'S', args: ['settings', 'put', 'global', 'x', '0'], timeoutMs: 1_000, successMarker: null }, null)).toMatchObject({ ok: false, code: 'SPAWN_FAILED' });
    expect(await a.execOut({ serial: 'S', args: ['settings', 'put', 'global', 'x', '0'], timeoutMs: 1_000, successMarker: null }, guard(false))).toMatchObject({ ok: false, code: 'LEASE_STALE' });
    expect(runner.calls).toHaveLength(0);
  });
  it('read-only commands match word for word', () => {
    expect(isReadOnlyArgs(['pm', 'list', 'packages'])).toBe(true);
    expect(isReadOnlyArgs(['pm', 'install', 'x.apk'])).toBe(false);
    expect(isReadOnlyArgs(['settings', 'get', 'global', 'k'])).toBe(true);
    expect(isReadOnlyArgs(['settings', 'put', 'global', 'k', 'v'])).toBe(false);
    expect(isReadOnlyArgs(['dumpsysx'])).toBe(false);
  });
  it('judges by the success marker, never by the exit code', async () => {
    const amFailed = new RecordingRunner({ stdout: new TextEncoder().encode('Starting: Intent { cmp=x/.Y }\nError type 3\n') });
    expect(await adapter(amFailed).execOut({ serial: 'S', args: ['am', 'start', '-W', '-n', 'x/.Y'], timeoutMs: 1_000, successMarker: 'Status: ok' }, guard()))
      .toMatchObject({ ok: false, code: 'MARKER_MISSING' });
    const empty = new RecordingRunner({ stdout: new Uint8Array() });
    expect(await adapter(empty).execOut({ serial: 'S', args: ['dumpsys', 'notification'], timeoutMs: 1_000, successMarker: null }, null)).toMatchObject({ ok: false, code: 'MARKER_MISSING' });
  });
  it('maps adb client errors, timeouts and spawn failures onto the port codes', async () => {
    const notFound = new RecordingRunner({ exitCode: 255, stdout: new Uint8Array(), stderr: "error: device 'SER-X' not found\n" });
    expect(await adapter(notFound).execOut({ serial: 'SER-X', args: ['getprop'], timeoutMs: 1_000, successMarker: null }, null)).toMatchObject({ ok: false, code: 'DEVICE_NOT_FOUND' });
    expect(await adapter(new RecordingRunner({ timedOut: true })).execOut({ serial: 'S', args: ['getprop'], timeoutMs: 1, successMarker: null }, null)).toMatchObject({ ok: false, code: 'TIMEOUT' });
    expect(await adapter(new RecordingRunner({ spawnError: 'spawn ENOENT' })).execOut({ serial: 'S', args: ['getprop'], timeoutMs: 1, successMarker: null }, null)).toMatchObject({ ok: false, code: 'SPAWN_FAILED' });
    expect(classifyAdbStderr('* cannot start server on remote host\nadb: failed to check server version: cannot connect to daemon')).toBe('SERVER_UNREACHABLE');
    expect(classifyAdbStderr('error: device unauthorized.')).toBe('DEVICE_UNAUTHORIZED');
    expect(classifyAdbStderr('error: device offline')).toBe('DEVICE_OFFLINE');
    expect(classifyAdbStderr('no permissions (missing udev rules? …)')).toBe('NO_PERMISSIONS');
  });
  it('serverVersion and listDevices use the host protocol, not a process', async () => {
    const runner = new RecordingRunner();
    const a = new AdbCliAdapter({ adbBin: 'adb', serverSocket: 'tcp:localhost:5037', runner,
      hostQuery: (_p, service) => Promise.resolve(service === 'host:version' ? { ok: true, payload: '0029', durationMs: 1 } : { ok: true, payload: 'SER-A\tunauthorized\n', durationMs: 1 }) });
    expect(await a.serverVersion(500)).toMatchObject({ ok: true, text: '0029' });
    expect(await a.listDevices(500)).toMatchObject({ ok: true, devices: [{ serial: 'SER-A', state: 'unauthorized', model: null }] });
    expect(runner.calls).toHaveLength(0);
  });
});
```

- [ ] **Step 2: Run them and see them fail**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/adapters/outbound/adb/process-runner.spec.ts src/adapters/outbound/adb/adb-socket.spec.ts src/adapters/outbound/adb/adb-cli.adapter.spec.ts`
Expected: FAIL, three suites, with `Cannot find module './process-runner'`, `Cannot find module './adb-socket'` and `Cannot find module './adb-cli.adapter'`.

- [ ] **Step 3: Implement**

`v2/services/phone/src/adapters/outbound/adb/process-runner.ts`:

```ts
// v2/services/phone/src/adapters/outbound/adb/process-runner.ts
import { spawn } from 'node:child_process';

export interface ProcessResult {
  exitCode: number | null;
  stdout: Uint8Array;
  stderr: string;
  /** The process could not start (ENOENT, EACCES): the message, else null. */
  spawnError: string | null;
  timedOut: boolean;
  aborted: boolean;
  truncated: boolean;
  durationMs: number;
}
export interface RunOptions { timeoutMs: number; signal?: AbortSignal; maxStdoutBytes?: number; cwd?: string; env?: Readonly<Record<string, string>> }
export interface ProcessRunner {
  run(bin: string, args: readonly string[], opts: RunOptions): Promise<ProcessResult>;
}

/** The only spawner of the phone service (spec §13.2 rule 5: child_process only under adapters/outbound/adb/** and
 *  …/host/**). An argv array, never a shell (`shell: false`), kept from v1's desktop/src/adb.ts; a bounded wait
 *  (SIGKILL at the timeout or on abort); binary stdout kept as bytes (screencap). Never rejects. */
export class NodeProcessRunner implements ProcessRunner {
  run(bin: string, args: readonly string[], opts: RunOptions): Promise<ProcessResult> {
    const started = performance.now();
    const maxBytes = opts.maxStdoutBytes ?? 32 * 1024 * 1024;
    return new Promise<ProcessResult>((resolve) => {
      const chunks: Uint8Array[] = [];
      let bytes = 0;
      let truncated = false;
      let stderr = '';
      let timedOut = false;
      let aborted = false;
      let spawnError: string | null = null;
      let settled = false;
      const child = spawn(bin, [...args], {
        shell: false, stdio: ['ignore', 'pipe', 'pipe'], windowsHide: true,
        ...(opts.cwd ? { cwd: opts.cwd } : {}), ...(opts.env ? { env: { ...process.env, ...opts.env } } : {}),
      });
      const kill = (): void => {
        if (child.exitCode === null && child.signalCode === null) child.kill('SIGKILL');
      };
      const timer = setTimeout(() => { timedOut = true; kill(); }, opts.timeoutMs);
      const onAbort = (): void => { aborted = true; kill(); };
      if (opts.signal) {
        if (opts.signal.aborted) onAbort();
        else opts.signal.addEventListener('abort', onAbort, { once: true });
      }
      child.stdout.on('data', (c: Buffer) => {
        if (bytes + c.length > maxBytes) { truncated = true; kill(); return; }
        bytes += c.length;
        chunks.push(new Uint8Array(c.buffer, c.byteOffset, c.byteLength));
      });
      child.stderr.on('data', (c: Buffer) => { if (stderr.length < 64 * 1024) stderr += c.toString('utf8'); });
      const finish = (exitCode: number | null): void => {
        if (settled) return;
        settled = true;
        clearTimeout(timer);
        opts.signal?.removeEventListener('abort', onAbort);
        const stdout = new Uint8Array(bytes);
        let at = 0;
        for (const c of chunks) { stdout.set(c, at); at += c.length; }
        resolve({ exitCode, stdout, stderr, spawnError, timedOut, aborted, truncated, durationMs: Math.round(performance.now() - started) });
      };
      child.on('error', (e: Error) => { spawnError = e.message; finish(null); });
      child.on('close', (code: number | null) => finish(code));
    });
  }
}
```

`v2/services/phone/src/adapters/outbound/adb/adb-socket.ts`:

```ts
// v2/services/phone/src/adapters/outbound/adb/adb-socket.ts
import { createConnection } from 'node:net';
import { encodeHostRequest, parseHostReplyHead, takeFrame } from '../../../domain/device/adb-protocol';

export type HostQueryResult =
  | { ok: true; payload: string; durationMs: number }
  | { ok: false; code: 'SERVER_UNREACHABLE' | 'TIMEOUT' | 'FAILED'; message: string; durationMs: number };

/** One request to the adb server's host protocol over TCP 127.0.0.1:<port> (host:version, host:devices): no adb
 *  process is spawned, so a missing server is reported, never auto-started (Contract addition of plan 05). */
export function adbHostQuery(port: number, service: string, timeoutMs: number): Promise<HostQueryResult> {
  const started = performance.now();
  const elapsed = (): number => Math.round(performance.now() - started);
  return new Promise<HostQueryResult>((resolve) => {
    let buffer = '';
    let done = false;
    const socket = createConnection({ host: '127.0.0.1', port });
    socket.setEncoding('latin1');
    const finish = (r: HostQueryResult): void => {
      if (done) return;
      done = true;
      clearTimeout(timer);
      socket.destroy();
      resolve(r);
    };
    const timer = setTimeout(() => finish({ ok: false, code: 'TIMEOUT', message: `no answer to ${service} in ${timeoutMs} ms`, durationMs: elapsed() }), timeoutMs);
    socket.on('connect', () => socket.write(encodeHostRequest(service), 'latin1'));
    socket.on('data', (chunk: string) => {
      buffer += chunk;
      const head = parseHostReplyHead(buffer);
      if (head.kind === 'incomplete') return;
      if (head.kind === 'fail') {
        if (head.message !== null) finish({ ok: false, code: 'FAILED', message: head.message, durationMs: elapsed() });
        return;
      }
      const frame = takeFrame(head.rest);
      if (frame) finish({ ok: true, payload: frame.payload, durationMs: elapsed() });
    });
    socket.on('error', (e: NodeJS.ErrnoException) =>
      finish({ ok: false, code: e.code === 'ECONNREFUSED' ? 'SERVER_UNREACHABLE' : 'FAILED', message: e.message, durationMs: elapsed() }));
    socket.on('close', () => finish({ ok: false, code: 'FAILED', message: `connection closed before the answer to ${service}`, durationMs: elapsed() }));
  });
}

/** "tcp:localhost:5037" → 5037. */
export function adbServerPort(serverSocket: string): number {
  const m = /^tcp:localhost:(\d+)$/.exec(serverSocket);
  if (!m?.[1]) throw new Error(`PHONE_ADB_SERVER_SOCKET must be tcp:localhost:<port>, got ${serverSocket}`);
  return Number(m[1]);
}
```

The adapter is a copy of the v1 wrapper, then edited. v1 is not changed. Run from the repository root:

```bash
cp desktop/src/adb.ts v2/services/phone/src/adapters/outbound/adb/adb-cli.adapter.ts
```

Edits, before → after (v1 line numbers of the 233-line `desktop/src/adb.ts`):

1. Lines 1–8 (imports of `child_process`, `util`, `fs/promises`, `os`, `path`, `./ui-dump` and `const run = promisify(execFile)`) → the imports of
   `@jeeta/contracts`, `../../../domain/device/adb-protocol`, `./adb-socket` and `./process-runner` shown below.
   `ui-dump` is not imported: UI automation is plans 11–13 (contracts §6.5 lifts `desktop/src/ui-dump.ts` separately).
2. Line 13 `const ADB_TIMEOUT_MS = Number(process.env.JEETA_ADB_TIMEOUT_MS ?? 20_000)` → removed. Every call carries
   its own `timeoutMs` (`AdbCall`); adapters read no environment (spec §6.1).
3. Lines 15–22 `interface DeviceInfo`, `class AdbError` → removed. Results are the port's `AdbResult` /
   `AdbErrorCode`, never a thrown error.
4. Lines 24–47 (the doc comment and `async function adb(args, serial)`) → `execOut(call, guard)` plus `toResult`. Kept from v1: the argv
   array ("never a shell string") and the bounded wait. Changed: `execFile('adb', …)` → `ProcessRunner.run(adbBin,
   ['-L', 'tcp:127.0.0.1:<port>', '-s', serial, 'exec-out', …args])` (pinned binary, client socket, `exec-out`
   instead of `shell`); `maxBuffer: 32 MB` → the runner's `maxStdoutBytes`; `err.code === 'ENOENT'` → `SPAWN_FAILED`;
   `err.killed` → `TIMEOUT`; stderr text → `classifyAdbStderr` codes; success = `successMarker` in stdout, never the
   exit code. New before the spawn: `refuse()` (command word, NUL, guard rules).
5. Lines 49–66 (the doc comment and `listDevices()` parsing `adb devices`) → `listDevices(timeoutMs)` over `host:devices` with
   `parseDeviceList` (the parsing idea kept; `unauthorized` / `no permissions` / `offline` become `AdbDeviceEntry`
   states instead of two string arrays).
6. Lines 68–80 `describeDevice()` (`adb shell getprop …`, `wm size`) → removed; `DeviceMonitor` (Task 12) reads
   `getprop` through `execOut`.
7. Lines 82–89 `KEYCODES`, 91–94 `ExecOutcome`, 96–140 (two doc comments and `readScreen()`) and 142–233 `execute()` → removed: no UI
   automation in product code (brief 05); every remaining device command is `exec-out`.
8. New: `serverVersion` (`host:version`, 4 hex digits), `reconnect`, `reboot`, `forceStop` (marker: no `pidof`
   output) to complete `AdbPort`.

After the edits the file is exactly:

`v2/services/phone/src/adapters/outbound/adb/adb-cli.adapter.ts`:

```ts
// v2/services/phone/src/adapters/outbound/adb/adb-cli.adapter.ts
// Lifted from desktop/src/adb.ts (copy, then edited: argv kept, `adb shell` gone, success markers, typed errors).
import { READ_ONLY_ADB_COMMANDS, type AdbCall, type AdbDeviceEntry, type AdbErrorCode, type AdbPort, type AdbResult, type LeaseGuard } from '@jeeta/contracts';
import { parseDeviceList } from '../../../domain/device/adb-protocol';
import { adbHostQuery, adbServerPort, type HostQueryResult } from './adb-socket';
import type { ProcessResult, ProcessRunner } from './process-runner';

/** The first exec-out argument goes to the device shell UNESCAPED (adb commandline.cpp: `cmd += argv[1]`; every
 *  later argument is wrapped by escape_arg). It must therefore be a plain command word — never text. Proven on an
 *  Android 14 emulator: ["printf %s; echo INJECTED"] as the first argument runs the second command. */
export const COMMAND_WORD_RE = /^[a-z][a-z0-9_.-]*$/;

export interface AdbCliOptions {
  adbBin: string;                       // PHONE_ADB_BIN (the pinned platform-tools, same binary as jeeta-adb)
  serverSocket: string;                 // PHONE_ADB_SERVER_SOCKET, "tcp:localhost:5037"
  runner: ProcessRunner;
  hostQuery?: (port: number, service: string, timeoutMs: number) => Promise<HostQueryResult>;
}

/** True when args start with one READ_ONLY_ADB_COMMANDS entry, word for word ("pm list" = args[0] 'pm', args[1] 'list'). */
export function isReadOnlyArgs(args: readonly string[]): boolean {
  return READ_ONLY_ADB_COMMANDS.some((entry) => entry.split(' ').every((word, i) => args[i] === word));
}

/** adb client error texts (stderr) → the port's codes. */
export function classifyAdbStderr(stderr: string): AdbErrorCode | null {
  if (/device '.*' not found|no devices\/emulators found/.test(stderr)) return 'DEVICE_NOT_FOUND';
  if (/device offline/.test(stderr)) return 'DEVICE_OFFLINE';
  if (/device unauthorized/.test(stderr)) return 'DEVICE_UNAUTHORIZED';
  if (/no permissions/.test(stderr)) return 'NO_PERMISSIONS';
  if (/cannot connect to daemon|Connection refused|cannot start server on remote host|failed to check server version/.test(stderr)) return 'SERVER_UNREACHABLE';
  return null;
}

const encoder = new TextEncoder();
const decoder = new TextDecoder('utf-8');
const fail = (code: AdbErrorCode, message: string, durationMs: number): AdbResult => ({ ok: false, code, message, durationMs });

function markerPresent(marker: string | RegExp | null, text: string, stdout: Uint8Array): boolean {
  if (marker === null) return stdout.length > 0;
  return typeof marker === 'string' ? text.includes(marker) : marker.test(text);
}

/** AdbPort over the pinned adb CLI (spec §7.5 "adb çağrıları", contracts §6.5(e)). Every device call is
 *  `adb -L tcp:127.0.0.1:<port> -s <serial> exec-out <argv…>`: a raw argv that adb escapes for the device shell,
 *  never `adb shell`. The client socket spec names 127.0.0.1, not "localhost": the adb client then never auto-starts
 *  a rival server when jeeta-adb is down ("cannot start server on remote host"), proven with platform-tools 37.0.1.
 *  The exit code of exec-out is meaningless (always 0 once connected): a call succeeds only on its success marker. */
export class AdbCliAdapter implements AdbPort {
  private readonly port: number;
  private readonly clientSpec: string;
  private readonly hostQuery: (port: number, service: string, timeoutMs: number) => Promise<HostQueryResult>;

  constructor(private readonly opts: AdbCliOptions) {
    this.port = adbServerPort(opts.serverSocket);
    this.clientSpec = `tcp:127.0.0.1:${this.port}`;
    this.hostQuery = opts.hostQuery ?? adbHostQuery;
  }

  async serverVersion(timeoutMs: number): Promise<AdbResult> {
    const r = await this.hostQuery(this.port, 'host:version', timeoutMs);
    if (!r.ok) return fail(r.code === 'TIMEOUT' ? 'TIMEOUT' : 'SERVER_UNREACHABLE', r.message, r.durationMs);
    if (!/^[0-9a-fA-F]{4}$/.test(r.payload)) return fail('MARKER_MISSING', 'host:version answer is not 4 hex digits', r.durationMs);
    return { ok: true, stdout: encoder.encode(r.payload), text: r.payload, durationMs: r.durationMs };
  }

  async listDevices(timeoutMs: number): Promise<{ ok: true; devices: AdbDeviceEntry[]; durationMs: number } | { ok: false; code: AdbErrorCode; message: string; durationMs: number }> {
    const r = await this.hostQuery(this.port, 'host:devices', timeoutMs);
    if (!r.ok) return { ok: false, code: r.code === 'TIMEOUT' ? 'TIMEOUT' : 'SERVER_UNREACHABLE', message: r.message, durationMs: r.durationMs };
    return { ok: true, devices: parseDeviceList(r.payload), durationMs: r.durationMs };
  }

  async execOut(call: AdbCall & { serial: string }, guard: LeaseGuard | null): Promise<AdbResult> {
    const refused = this.refuse(call.args, guard);
    if (refused) return refused;
    const r = await this.opts.runner.run(this.opts.adbBin, ['-L', this.clientSpec, '-s', call.serial, 'exec-out', ...call.args], {
      timeoutMs: call.timeoutMs, ...(guard ? { signal: guard.signal } : {}),
    });
    return this.toResult(r, call.successMarker);
  }

  async reconnect(serial: string, timeoutMs: number): Promise<AdbResult> {
    const r = await this.opts.runner.run(this.opts.adbBin, ['-L', this.clientSpec, '-s', serial, 'reconnect'], { timeoutMs });
    return this.toResult(r, /reconnecting/);
  }

  async reboot(serial: string, timeoutMs: number, guard: LeaseGuard): Promise<AdbResult> {
    if (!guard.isCurrent() || guard.signal.aborted) return fail('LEASE_STALE', 'lease guard is not current', 0);
    const r = await this.opts.runner.run(this.opts.adbBin, ['-L', this.clientSpec, '-s', serial, 'reboot'], { timeoutMs, signal: guard.signal });
    // `adb reboot` is a host-side service call (not exec-out): it prints nothing and its exit code is meaningful.
    if (r.exitCode === 0 && !r.timedOut && !r.aborted && r.spawnError === null) return { ok: true, stdout: r.stdout, text: '', durationMs: r.durationMs };
    const mapped = this.toResult(r, null);
    return mapped.ok ? fail('SPAWN_FAILED', `adb reboot exited with ${String(r.exitCode)}`, r.durationMs) : mapped;
  }

  async forceStop(serial: string, pkg: string, guard: LeaseGuard): Promise<AdbResult> {
    const stop = await this.execOut({ serial, args: ['am', 'force-stop', pkg], timeoutMs: 5_000, successMarker: /[\s\S]*/ }, guard);
    if (!stop.ok) return stop;
    // `am force-stop` prints nothing: the package having no process left is the success marker.
    const pid = await this.execOut({ serial, args: ['pidof', pkg], timeoutMs: 5_000, successMarker: /[\s\S]*/ }, null);
    if (!pid.ok) return pid;
    return pid.text.trim() === '' ? { ok: true, stdout: pid.stdout, text: '', durationMs: stop.durationMs + pid.durationMs }
      : fail('MARKER_MISSING', `${pkg} still has a process after force-stop`, stop.durationMs + pid.durationMs);
  }

  private refuse(args: readonly string[], guard: LeaseGuard | null): AdbResult | null {
    if (args.length === 0 || !COMMAND_WORD_RE.test(args[0] ?? '')) return fail('SPAWN_FAILED', 'the first exec-out argument must be a command word', 0);
    if (args.some((a) => a.includes('\0'))) return fail('SPAWN_FAILED', 'an argument contains NUL', 0);
    if (guard === null && !isReadOnlyArgs(args)) return fail('SPAWN_FAILED', 'a device-mutating call needs a lease guard', 0);
    if (guard !== null && (!guard.isCurrent() || guard.signal.aborted)) return fail('LEASE_STALE', 'lease guard is not current', 0);
    return null;
  }

  private toResult(r: ProcessResult, marker: string | RegExp | null): AdbResult {
    if (r.spawnError !== null) return fail('SPAWN_FAILED', r.spawnError, r.durationMs);
    if (r.aborted) return fail('ABORTED', 'aborted (lease ended)', r.durationMs);
    if (r.timedOut) return fail('TIMEOUT', 'adb did not answer in time', r.durationMs);
    const classified = classifyAdbStderr(r.stderr);
    if (classified && (r.exitCode !== 0 || r.stdout.length === 0)) return fail(classified, r.stderr.trim().slice(0, 300), r.durationMs);
    const text = decoder.decode(r.stdout);
    if (!markerPresent(marker, text, r.stdout)) return fail('MARKER_MISSING', 'success marker not in the output', r.durationMs);
    return { ok: true, stdout: r.stdout, text, durationMs: r.durationMs };
  }
}
```

- [ ] **Step 4: Run them and see them pass**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/adapters/outbound/adb/process-runner.spec.ts src/adapters/outbound/adb/adb-socket.spec.ts src/adapters/outbound/adb/adb-cli.adapter.spec.ts`
Expected: `Tests: 15 passed, 15 total`.

Then confirm v1 is untouched, from the repository root: `git status --short desktop/` prints nothing.

- [ ] **Step 5: Commit**

```bash
git add v2/services/phone/src/adapters/outbound/adb/process-runner.ts v2/services/phone/src/adapters/outbound/adb/process-runner.spec.ts \
  v2/services/phone/src/adapters/outbound/adb/adb-socket.ts v2/services/phone/src/adapters/outbound/adb/adb-socket.spec.ts \
  v2/services/phone/src/adapters/outbound/adb/adb-cli.adapter.ts v2/services/phone/src/adapters/outbound/adb/adb-cli.adapter.spec.ts \
  v2/services/phone/test/support/fake-adb-server.ts \
  && git commit -m "feat(v2-phone): lift the adb wrapper as an exec-out adapter with raw argv and success markers"
```

### Task 9: Device state by event — the `host:track-devices` tracker

**Files:**
- Create: `v2/services/phone/src/adapters/outbound/adb/adb-device-tracker.adapter.ts`
- Test: `v2/services/phone/src/adapters/outbound/adb/adb-device-tracker.adapter.spec.ts`

**Interfaces:**
- Consumes: `Scheduler`, `TimerHandle`, `RealScheduler` from `@jeeta/kernel` (plan 01a, contracts §3.1: `Scheduler { setTimeout(fn, ms): TimerHandle }`); `encodeHostRequest`, `FrameDecoder`, `parseDeviceList`, `parseHostReplyHead` (Task 4); `DeviceTrackerPort`, `DeviceTrackerListener` (Task 6); `FakeAdbServer` (Task 8).
- Produces: `TRACKER_MIN_BACKOFF_MS = 1_000`, `TRACKER_MAX_BACKOFF_MS = 10_000`, `class AdbSocketDeviceTracker implements DeviceTrackerPort` with `constructor(opts: { port: number; scheduler: Scheduler })`.

Spec §9.1 K1: the phone learns the device state from the adb server's `track-devices` event, so a pulled cable is
seen when the server sees it (spec B2: red ≤ 3 s at the monitor) instead of at the next poll. A lost server is
reported at once (`onConnection(false, …)`), and the tracker reconnects by itself with back-off 1 s → 10 s (spec
§9.5 L0). It reports transitions only (one `onConnection` per change).

- [ ] **Step 1: Write the failing test**

`v2/services/phone/src/adapters/outbound/adb/adb-device-tracker.adapter.spec.ts`:

```ts
// v2/services/phone/src/adapters/outbound/adb/adb-device-tracker.adapter.spec.ts
import { RealScheduler } from '@jeeta/kernel';
import type { AdbDeviceEntry } from '@jeeta/contracts';
import { FakeAdbServer } from '../../../../test/support/fake-adb-server';
import { AdbSocketDeviceTracker } from './adb-device-tracker.adapter';

async function until(cond: () => boolean, timeoutMs = 5_000): Promise<void> {
  const end = Date.now() + timeoutMs;
  while (!cond()) {
    if (Date.now() > end) throw new Error('condition not met in time');
    await new Promise((r) => setTimeout(r, 20));
  }
}

describe('AdbSocketDeviceTracker (host:track-devices)', () => {
  it('reports the list at once, every change, a lost server, and reconnects with back-off (L0)', async () => {
    const server = new FakeAdbServer();
    await server.start();
    const lists: Array<ReadonlyArray<AdbDeviceEntry>> = [];
    const connections: boolean[] = [];
    const tracker = new AdbSocketDeviceTracker({ port: server.port, scheduler: new RealScheduler() });
    tracker.start({ onDevices: (d) => lists.push(d), onConnection: (c) => connections.push(c) });
    await until(() => lists.length === 1);
    expect(lists[0]).toEqual([{ serial: 'SER-A', state: 'device', model: null }]);
    expect(tracker.connected()).toBe(true);

    server.pushDevices('');                       // USB pulled
    await until(() => lists.length === 2);
    expect(lists[1]).toEqual([]);

    const port = server.port;
    await server.stop();                          // jeeta-adb restarted
    await until(() => connections.includes(false));
    expect(tracker.connected()).toBe(false);
    const back = new FakeAdbServer();
    back.devices = 'SER-A\tunauthorized\n';
    await back.start(port);
    await until(() => lists.length === 3, 8_000);
    expect(lists[2]).toEqual([{ serial: 'SER-A', state: 'unauthorized', model: null }]);
    expect(connections).toEqual([true, false, true]);
    await tracker.stop();
    await back.stop();
  }, 20_000);
});
```

- [ ] **Step 2: Run it and see it fail**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/adapters/outbound/adb/adb-device-tracker.adapter.spec.ts`
Expected: FAIL with `Cannot find module './adb-device-tracker.adapter' from 'src/adapters/outbound/adb/adb-device-tracker.adapter.spec.ts'`.

- [ ] **Step 3: Implement**

`v2/services/phone/src/adapters/outbound/adb/adb-device-tracker.adapter.ts`:

```ts
// v2/services/phone/src/adapters/outbound/adb/adb-device-tracker.adapter.ts
import { createConnection, type Socket } from 'node:net';
import type { Scheduler, TimerHandle } from '@jeeta/kernel';
import { encodeHostRequest, FrameDecoder, parseDeviceList, parseHostReplyHead } from '../../../domain/device/adb-protocol';
import type { DeviceTrackerListener, DeviceTrackerPort } from '../../../application/ports/device-tracker.port';

export const TRACKER_MIN_BACKOFF_MS = 1_000;
export const TRACKER_MAX_BACKOFF_MS = 10_000;

/** host:track-devices over TCP 127.0.0.1:<port> (spec §9.1 K1: state by event). The adb server answers OKAY, sends the
 *  current list at once, then one frame per change. A closed or refused connection is reported and retried with
 *  back-off 1 s → 10 s (spec §9.5 L0); a successful OKAY resets the back-off. No adb process is spawned. */
export class AdbSocketDeviceTracker implements DeviceTrackerPort {
  private socket: Socket | null = null;
  private timer: TimerHandle | null = null;
  private backoffMs = TRACKER_MIN_BACKOFF_MS;
  private isConnected = false;
  private reported: boolean | null = null;
  private stopped = true;
  private listener: DeviceTrackerListener | null = null;

  constructor(private readonly opts: { port: number; scheduler: Scheduler }) {}

  start(listener: DeviceTrackerListener): void {
    this.listener = listener;
    this.stopped = false;
    this.connect();
  }

  connected(): boolean {
    return this.isConnected;
  }

  stop(): Promise<void> {
    this.stopped = true;
    this.timer?.cancel();
    this.timer = null;
    this.socket?.destroy();
    this.socket = null;
    return Promise.resolve();
  }

  private connect(): void {
    if (this.stopped) return;
    let buffer = '';
    let okay = false;
    const decoder = new FrameDecoder();
    const socket = createConnection({ host: '127.0.0.1', port: this.opts.port });
    this.socket = socket;
    socket.setEncoding('latin1');
    socket.on('connect', () => socket.write(encodeHostRequest('host:track-devices'), 'latin1'));
    socket.on('data', (chunk: string) => {
      if (!okay) {
        buffer += chunk;
        const head = parseHostReplyHead(buffer);
        if (head.kind === 'incomplete') return;
        if (head.kind === 'fail') { socket.destroy(new Error(head.message ?? 'FAIL')); return; }
        okay = true;
        this.backoffMs = TRACKER_MIN_BACKOFF_MS;
        this.setConnected(true, null);
        chunk = head.rest;
      }
      try {
        for (const frame of decoder.push(chunk)) this.listener?.onDevices(parseDeviceList(frame));
      } catch (e) {
        socket.destroy(e instanceof Error ? e : new Error(String(e)));
      }
    });
    let lastError: string | null = null;
    socket.on('error', (e: Error) => { lastError = e.message; });
    socket.on('close', () => {
      if (this.socket === socket) this.socket = null;
      this.setConnected(false, lastError ?? 'connection closed');
      if (this.stopped) return;
      const wait = this.backoffMs;
      this.backoffMs = Math.min(this.backoffMs * 2, TRACKER_MAX_BACKOFF_MS);
      this.timer = this.opts.scheduler.setTimeout(() => this.connect(), wait);
    });
  }

  /** Reports transitions only (and the first failure at start), not every retry. */
  private setConnected(value: boolean, error: string | null): void {
    this.isConnected = value;
    if (this.reported === value) return;
    this.reported = value;
    this.listener?.onConnection(value, error);
  }
}
```

- [ ] **Step 4: Run it and see it pass**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/adapters/outbound/adb/adb-device-tracker.adapter.spec.ts`
Expected: `Tests: 1 passed, 1 total`.

- [ ] **Step 5: Commit**

```bash
git add v2/services/phone/src/adapters/outbound/adb/adb-device-tracker.adapter.ts v2/services/phone/src/adapters/outbound/adb/adb-device-tracker.adapter.spec.ts \
  && git commit -m "feat(v2-phone): follow the device list through host:track-devices with reconnect back-off"
```

### Task 10: Host, Appium and risk-gate adapters

**Files:**
- Create: `v2/services/phone/src/adapters/outbound/host/systemd-units.adapter.ts`, `host-inspector.adapter.ts`, `unit-restart-counts.ts`, `prisma-status.ts` (all under `v2/services/phone/src/adapters/outbound/host/`)
- Create: `v2/services/phone/src/adapters/outbound/http/appium-status.adapter.ts`
- Create: `v2/services/phone/src/adapters/outbound/bus/risk-gate.kv-adapter.ts`
- Test: `v2/services/phone/src/adapters/outbound/host/host-adapters.spec.ts`, `v2/services/phone/src/adapters/outbound/http/appium-status.adapter.spec.ts`, `v2/services/phone/src/adapters/outbound/bus/risk-gate.kv-adapter.spec.ts`

**Interfaces:**
- Consumes: `ProcessRunner`, `ProcessResult`, `RunOptions` (Task 8); `HostUnits`, `HostInspector`, `AppiumServerProbe`, `RiskGatePort` (Task 6); `parseRiskAccepted`, `RISK_GATE_STALE_MS` (Task 4); `MessageBus.kvGet(bucket: KvBucketName, key: string): Promise<KvEntry | null>`, `InMemoryBus` and `InMemoryBusNetwork` from `@jeeta/bus` (plan 01b, contracts §3.3; the fake enforces the KV writers of §5.5, so the test writes as `auth`); `Clock`, `FakeClock` from `@jeeta/kernel` (plan 01a); `AppError` from `@jeeta/contracts`.
- Produces: `class SystemdUnits implements HostUnits` (`constructor(opts: { systemctlBin: string; runner: ProcessRunner; timeoutMs?: number })`); `parseSsListening(output: string): Array<{ address: string; port: number }>`, `class HostInspectorAdapter implements HostInspector` (`constructor(opts: { runner: ProcessRunner; ssBin?: string; systemctlBin: string })`); `class UnitRestartCounts { constructor(units: HostUnits); refresh(): Promise<void>; adb(): number | null; appium(): number | null }`; `prismaMigrateStatus(opts: { runner; serviceDir; databaseUrl; out }): Promise<number>`; `class AppiumStatusProbe implements AppiumServerProbe` (`constructor(baseUrl: string)`); `class KvRiskGate implements RiskGatePort { constructor(bus: Pick<MessageBus, 'kvGet'>, clock: Clock); poll(): Promise<void>; accepted(); lastReadAgeMs() }`.

`systemctl` runs through the polkit rule of Task 19 (restart of exactly the two units); `restartCount` reads
`systemctl show -p NRestarts --value` (heartbeat metrics `systemdRestarts.adb|.appium`). Appium 3.8.0's `/status`
answers `{"value":{"ready":true,…,"build":{"version":"3.8.0"}}}` (proven). The risk gate reads the key with a direct
`kvGet` every 5 s (Contract addition C18) and stays closed until the first successful read; a failed read keeps
the last value while `lastReadAgeMs` grows, and once no read has succeeded for `RISK_GATE_STALE_MS` (60 s) the gate is
closed again (contracts §5.5: an unreadable key means closed).

- [ ] **Step 1: Write the failing tests**

`v2/services/phone/src/adapters/outbound/host/host-adapters.spec.ts`:

```ts
// v2/services/phone/src/adapters/outbound/host/host-adapters.spec.ts
import type { ProcessResult, ProcessRunner } from '../adb/process-runner';
import { parseSsListening } from './host-inspector.adapter';
import { SystemdUnits } from './systemd-units.adapter';

const result = (stdout: string, exitCode = 0): ProcessResult => ({
  exitCode, stdout: new TextEncoder().encode(stdout), stderr: '', spawnError: null, timedOut: false, aborted: false, truncated: false, durationMs: 1,
});
class ScriptRunner implements ProcessRunner {
  readonly calls: Array<readonly string[]> = [];
  constructor(private readonly answer: (args: readonly string[]) => ProcessResult) {}
  run(_bin: string, args: readonly string[]): Promise<ProcessResult> { this.calls.push(args); return Promise.resolve(this.answer(args)); }
}

describe('host adapters', () => {
  it('parses `ss -Hltn` local endpoints (IPv4, IPv6, wildcard)', () => {
    expect(parseSsListening('LISTEN 0      4096       127.0.0.1:5037      0.0.0.0:*\nLISTEN 0 4096 [::1]:5037 [::]:*\nLISTEN 0 128 *:22 *:*\n'))
      .toEqual([{ address: '127.0.0.1', port: 5037 }, { address: '[::1]', port: 5037 }, { address: '*', port: 22 }]);
  });
  it('reads NRestarts with systemctl show; unreadable is null', async () => {
    const runner = new ScriptRunner((args) => (args.includes('jeeta-adb.service') ? result('3\n') : result('', 1)));
    const units = new SystemdUnits({ systemctlBin: '/usr/bin/systemctl', runner });
    expect(await units.restartCount('jeeta-adb')).toBe(3);
    expect(await units.restartCount('jeeta-appium')).toBeNull();
    expect(runner.calls[0]).toEqual(['show', '-p', 'NRestarts', '--value', 'jeeta-adb.service']);
  });
  it('restart goes through systemctl restart (the polkit rule allows exactly the two units)', async () => {
    const runner = new ScriptRunner(() => result(''));
    expect((await new SystemdUnits({ systemctlBin: 'systemctl', runner }).restart('jeeta-appium')).ok).toBe(true);
    expect(runner.calls[0]).toEqual(['restart', 'jeeta-appium.service']);
  });
});
```

`v2/services/phone/src/adapters/outbound/http/appium-status.adapter.spec.ts`:

```ts
// v2/services/phone/src/adapters/outbound/http/appium-status.adapter.spec.ts
import { createServer, type Server } from 'node:http';
import { AppiumStatusProbe } from './appium-status.adapter';

function serve(status: number, body: string): Promise<{ server: Server; url: string }> {
  return new Promise((resolve) => {
    const server = createServer((_req, res) => { res.writeHead(status, { 'content-type': 'application/json' }); res.end(body); });
    server.listen(0, '127.0.0.1', () => {
      const a = server.address();
      resolve({ server, url: `http://127.0.0.1:${typeof a === 'object' && a ? a.port : 0}` });
    });
  });
}

describe('AppiumStatusProbe', () => {
  it('up for the answer Appium 3.8.0 gives', async () => {
    const { server, url } = await serve(200, '{"value":{"ready":true,"message":"The server is ready to accept new connections","build":{"version":"3.8.0"}}}');
    expect((await new AppiumStatusProbe(url).status(800)).up).toBe(true);
    server.close();
  });
  it('down for ready:false, a 500, or nothing listening', async () => {
    const a = await serve(200, '{"value":{"ready":false}}');
    expect((await new AppiumStatusProbe(a.url).status(800)).up).toBe(false);
    a.server.close();
    const b = await serve(500, '{}');
    expect((await new AppiumStatusProbe(b.url).status(800)).up).toBe(false);
    b.server.close();
    expect(await new AppiumStatusProbe('http://127.0.0.1:9').status(300)).toEqual({ up: false, latencyMs: null });
  });
});
```

`v2/services/phone/src/adapters/outbound/bus/risk-gate.kv-adapter.spec.ts`:

```ts
// v2/services/phone/src/adapters/outbound/bus/risk-gate.kv-adapter.spec.ts
import { FakeClock } from '@jeeta/kernel';
import { InMemoryBus, InMemoryBusNetwork } from '@jeeta/bus';
import { KvRiskGate } from './risk-gate.kv-adapter';

const VALUE = JSON.stringify({
  acceptanceId: '01900000-0000-7000-8000-000000000101', operatorId: '01900000-0000-7000-8000-000000000102',
  item: 'META_TERMS_PHONE_CHANNELS', statementVersion: '2026-10-02', acceptedAt: '2026-10-02T10:00:00.000Z',
});

describe('KvRiskGate (v2-control/metaRiskAccepted)', () => {
  it('closed until read; opens on a valid value; a lost bus keeps the last value for 60 s, then closes', async () => {
    const clock = new FakeClock();
    // Only auth may write v2-control/metaRiskAccepted (contracts §5.5, §5.7; InMemoryBus enforces the writers):
    // the phone's bus reads, a second bus on the same network plays auth.
    const network = new InMemoryBusNetwork();
    const bus = new InMemoryBus({ service: 'phone', tenantId: '01900000-0000-7000-8000-000000000001', clock, scheduler: clock, network });
    const auth = new InMemoryBus({ service: 'auth', tenantId: '01900000-0000-7000-8000-000000000001', clock, scheduler: clock, network });
    await expect(bus.kvPut('v2-control', 'metaRiskAccepted', VALUE)).rejects.toBeDefined();
    const gate = new KvRiskGate(bus, clock);
    expect(gate.accepted()).toBeNull();
    await gate.poll();
    expect(gate.accepted()).toBe(false);
    await auth.kvPut('v2-control', 'metaRiskAccepted', VALUE);
    await gate.poll();
    expect(gate.accepted()).toBe(true);
    await clock.advance(5_000);
    expect(gate.lastReadAgeMs()).toBe(5_000);
    bus.setConnected(false);
    await expect(gate.poll()).rejects.toBeDefined();
    expect(gate.accepted()).toBe(true);
    await clock.advance(55_001);                        // 60 001 ms since the last successful read
    expect(gate.accepted()).toBe(false);
    expect(gate.lastReadAgeMs()).toBe(60_001);
    bus.setConnected(true);
    await gate.poll();
    expect(gate.accepted()).toBe(true);
    await auth.kvPut('v2-control', 'metaRiskAccepted', '{"broken":');
    await gate.poll();
    expect(gate.accepted()).toBe(false);
  });
});
```

- [ ] **Step 2: Run them and see them fail**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/adapters/outbound/host src/adapters/outbound/http src/adapters/outbound/bus`
Expected: FAIL, three suites, with `Cannot find module './host-inspector.adapter'`, `Cannot find module './appium-status.adapter'` and `Cannot find module './risk-gate.kv-adapter'`.

- [ ] **Step 3: Implement**

`v2/services/phone/src/adapters/outbound/host/systemd-units.adapter.ts`:

```ts
// v2/services/phone/src/adapters/outbound/host/systemd-units.adapter.ts
import { domainError, err, ok, type Result } from '@jeeta/kernel';
import type { AppError } from '@jeeta/contracts';
import type { HostUnits } from '../../../application/ports/host-units.port';
import type { ProcessRunner } from '../adb/process-runner';

const decoder = new TextDecoder();

/** HostUnits over systemctl (PHONE_SYSTEMCTL_BIN). `show` needs no privilege; `restart` of exactly jeeta-adb and
 *  jeeta-appium is allowed to user jeeta-phone by v2/deploy/host/polkit/50-jeeta-phone.rules. */
export class SystemdUnits implements HostUnits {
  constructor(private readonly opts: { systemctlBin: string; runner: ProcessRunner; timeoutMs?: number }) {}

  async restartCount(unit: 'jeeta-adb' | 'jeeta-appium'): Promise<number | null> {
    const r = await this.opts.runner.run(this.opts.systemctlBin, ['show', '-p', 'NRestarts', '--value', `${unit}.service`], { timeoutMs: this.opts.timeoutMs ?? 2_000 });
    const text = decoder.decode(r.stdout).trim();
    return r.exitCode === 0 && /^\d+$/.test(text) ? Number(text) : null;
  }

  async restart(unit: 'jeeta-adb' | 'jeeta-appium'): Promise<Result<void, AppError>> {
    const r = await this.opts.runner.run(this.opts.systemctlBin, ['restart', `${unit}.service`], { timeoutMs: 30_000 });
    if (r.exitCode === 0) return ok(undefined);
    return err(domainError('COMMON_INTERNAL', `systemctl restart ${unit} failed (${String(r.exitCode)}): ${r.stderr.trim().slice(0, 200)}`, { retriable: true }));
  }
}
```

`v2/services/phone/src/adapters/outbound/host/host-inspector.adapter.ts`:

```ts
// v2/services/phone/src/adapters/outbound/host/host-inspector.adapter.ts
import { readFile } from 'node:fs/promises';
import type { HostInspector } from '../../../application/ports/host-inspector.port';
import type { ProcessRunner } from '../adb/process-runner';

const decoder = new TextDecoder();

/** `ss -Hltn` → [{address, port}] from the "Local Address:Port" column ("127.0.0.1:5037", "[::1]:5037", "*:22"). */
export function parseSsListening(output: string): Array<{ address: string; port: number }> {
  const out: Array<{ address: string; port: number }> = [];
  for (const line of output.split('\n')) {
    const cols = line.trim().split(/\s+/);
    const local = cols[3];
    if (!local) continue;
    const m = /^(.*):(\d+)$/.exec(local);
    if (m?.[1] !== undefined && m[2] !== undefined) out.push({ address: m[1], port: Number(m[2]) });
  }
  return out;
}

export class HostInspectorAdapter implements HostInspector {
  constructor(private readonly opts: { runner: ProcessRunner; ssBin?: string; systemctlBin: string }) {}

  async listeningTcp(): Promise<ReadonlyArray<{ address: string; port: number }> | null> {
    const r = await this.opts.runner.run(this.opts.ssBin ?? '/usr/bin/ss', ['-Hltn'], { timeoutMs: 3_000 });
    return r.exitCode === 0 ? parseSsListening(decoder.decode(r.stdout)) : null;
  }

  async readText(path: string): Promise<string | null> {
    try {
      return await readFile(path, 'utf8');
    } catch {
      return null;
    }
  }

  async unitActive(unit: string): Promise<boolean> {
    const r = await this.opts.runner.run(this.opts.systemctlBin, ['is-active', unit], { timeoutMs: 3_000 });
    return decoder.decode(r.stdout).trim() === 'active';
  }
}
```

`v2/services/phone/src/adapters/outbound/host/unit-restart-counts.ts`:

```ts
// v2/services/phone/src/adapters/outbound/host/unit-restart-counts.ts
import type { HostUnits } from '../../../application/ports/host-units.port';

/** Memory cache of systemd's NRestarts for jeeta-adb / jeeta-appium (heartbeat metrics systemdRestarts.adb and
 *  .appium, D227); refreshed every 10th phone.device-watch tick, so heartbeats never spawn systemctl. */
export class UnitRestartCounts {
  private counts: { adb: number | null; appium: number | null } = { adb: null, appium: null };

  constructor(private readonly units: HostUnits) {}

  async refresh(): Promise<void> {
    this.counts = { adb: await this.units.restartCount('jeeta-adb'), appium: await this.units.restartCount('jeeta-appium') };
  }

  adb(): number | null {
    return this.counts.adb;
  }

  appium(): number | null {
    return this.counts.appium;
  }
}
```

`jeeta-phone migrate status` runs Prisma's own CLI from the release directory (contracts §6.5(i) CLI):

`v2/services/phone/src/adapters/outbound/host/prisma-status.ts`:

```ts
// v2/services/phone/src/adapters/outbound/host/prisma-status.ts
import { join } from 'node:path';
import type { ProcessRunner } from '../adb/process-runner';

/** `jeeta-phone migrate status` (contracts §6.5(i)): `prisma migrate status --config prisma.config.ts`, run in the
 *  release directory. Prints Prisma's own output; returns its exit code. */
export async function prismaMigrateStatus(opts: { runner: ProcessRunner; serviceDir: string; databaseUrl: string; out: (s: string) => void }): Promise<number> {
  const r = await opts.runner.run(join(opts.serviceDir, 'node_modules', '.bin', 'prisma'), ['migrate', 'status', '--config', 'prisma.config.ts'], {
    timeoutMs: 60_000, cwd: opts.serviceDir, env: { DATABASE_URL: opts.databaseUrl },
  });
  opts.out(new TextDecoder().decode(r.stdout) + r.stderr);
  return r.exitCode ?? 1;
}
```

`v2/services/phone/src/adapters/outbound/http/appium-status.adapter.ts`:

```ts
// v2/services/phone/src/adapters/outbound/http/appium-status.adapter.ts
import type { AppiumServerProbe } from '../../../application/ports/appium-server.port';

/** GET <PHONE_APPIUM_URL>/status. Appium 3.8.0 answers {"value":{"ready":true,"message":…,"build":{"version":"3.8.0"}}}
 *  (proven in plan 05); up iff HTTP 200 and value.ready === true. */
export class AppiumStatusProbe implements AppiumServerProbe {
  constructor(private readonly baseUrl: string) {}

  async status(timeoutMs: number): Promise<{ up: boolean; latencyMs: number | null }> {
    const started = performance.now();
    try {
      const res = await fetch(new URL('/status', this.baseUrl), { signal: AbortSignal.timeout(timeoutMs) });
      const body = (await res.json()) as { value?: { ready?: unknown } };
      const latencyMs = Math.round(performance.now() - started);
      return { up: res.status === 200 && body.value?.ready === true, latencyMs };
    } catch {
      return { up: false, latencyMs: null };
    }
  }
}
```

`v2/services/phone/src/adapters/outbound/bus/risk-gate.kv-adapter.ts`:

```ts
// v2/services/phone/src/adapters/outbound/bus/risk-gate.kv-adapter.ts
import type { Clock } from '@jeeta/kernel';
import type { MessageBus } from '@jeeta/bus';
import { parseRiskAccepted, RISK_GATE_STALE_MS } from '../../../domain/risk/risk-gate';
import type { RiskGatePort } from '../../../application/ports/risk-gate.port';

/** RiskGatePort over KV v2-control/metaRiskAccepted (contracts §5.5). The phone.control-poll ticker (5 s) calls
 *  poll(); a direct get, never a watcher (D77). Never read = closed (D186); a failed read keeps the last value, but a
 *  value not re-read for RISK_GATE_STALE_MS is closed again (contracts §5.5 "unreadable means closed", C18). */
export class KvRiskGate implements RiskGatePort {
  private value: boolean | null = null;
  private lastReadMs: number | null = null;

  constructor(private readonly bus: Pick<MessageBus, 'kvGet'>, private readonly clock: Clock) {}

  async poll(): Promise<void> {
    const entry = await this.bus.kvGet('v2-control', 'metaRiskAccepted');
    this.value = parseRiskAccepted(entry?.value ?? null).accepted;
    this.lastReadMs = this.clock.monotonicMs();
  }

  accepted(): boolean | null {
    if (this.value === null || this.lastReadMs === null) return null;
    return this.clock.monotonicMs() - this.lastReadMs > RISK_GATE_STALE_MS ? false : this.value;
  }

  lastReadAgeMs(): number | null {
    return this.lastReadMs === null ? null : this.clock.monotonicMs() - this.lastReadMs;
  }
}
```

- [ ] **Step 4: Run them and see them pass**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/adapters/outbound/host src/adapters/outbound/http src/adapters/outbound/bus`
Expected: `Tests: 6 passed, 6 total`.

- [ ] **Step 5: Commit**

```bash
git add v2/services/phone/src/adapters/outbound/host v2/services/phone/src/adapters/outbound/http v2/services/phone/src/adapters/outbound/bus \
  && git commit -m "feat(v2-phone): add systemctl, ss, Appium status and KV risk-gate adapters"
```

### Task 11: Postgres repositories, proven by the same contract suites

**Files:**
- Create: `v2/services/phone/src/adapters/outbound/persistence/device.repository.pg.ts`, `v2/services/phone/src/adapters/outbound/persistence/doctor-attestation.repository.pg.ts`
- Test: `v2/services/phone/test/contracts/device-repository.pg.contract.spec.ts`, `v2/services/phone/test/contracts/doctor-attestation.pg.contract.spec.ts`

**Interfaces:**
- Consumes: `txOf(tx: TxHandle)`, `type SqlClient`, `PrismaUnitOfWork`, `PgConsumedEvents`, `PgProcessedCommands`, `PgAuditLog` from `@jeeta/persistence-pg` (plan 01b, contracts §3.4); `createTestSchema(pg, { service, serviceDir }): Promise<TestSchema>` (`runtimeUrl`, `schema`, `drop()`), `startPostgres(): Promise<PgContainer>`, `requireDocker()` from `@jeeta/test-kit` (contracts §3.8); `deviceRepositoryCases`, `doctorAttestationCases`, the fakes (Tasks 6, 7); `createPrismaClient(connectionString, { max, schema? })` (Task 2).
- Produces: `class PgDeviceRepository implements DeviceRepository` (`constructor(db: SqlClient)`), `class PgDoctorAttestationRepository implements DoctorAttestationRepository` (`constructor(db: SqlClient)`).

Raw SQL through the service's Prisma client; every statement carries `"tenantId"` (spec §13.2 rule 6); the
baseline's `CHECK`s guard the enum columns. Attestations are read from `audit_log` with `DISTINCT ON` (newest per
item). The contract lane uses Docker and fails — never skips — when Docker is missing (contracts §11 b.5).
`describeRepositoryContract` always registers the `[memory]` run as well, so the contract lane repeats it.

- [ ] **Step 1: Write the failing tests**

`v2/services/phone/test/contracts/device-repository.pg.contract.spec.ts`:

```ts
// v2/services/phone/test/contracts/device-repository.pg.contract.spec.ts
import { join } from 'node:path';
import { SystemClock } from '@jeeta/kernel';
import type { TxHandle } from '@jeeta/persistence';
import { PgConsumedEvents, PgProcessedCommands, PrismaUnitOfWork } from '@jeeta/persistence-pg';
import { createTestSchema, describeRepositoryContract, requireDocker, startPostgres, type PgContainer, type TestSchema } from '@jeeta/test-kit';
import { createPrismaClient } from '../../src/adapters/outbound/persistence/prisma-client';
import { PgDeviceRepository } from '../../src/adapters/outbound/persistence/device.repository.pg';
import { InMemoryDeviceRepository } from '../fakes/in-memory-device.repository.fake';
import { deviceRepositoryCases, type DeviceRepoSubject } from './device-repository.contract';

let pg: PgContainer;
let schema: TestSchema;
beforeAll(async () => {
  await requireDocker();
  pg = await startPostgres();
  schema = await createTestSchema(pg, { service: 'phone', serviceDir: join(__dirname, '..', '..') });
}, 120_000);
afterAll(async () => {
  await schema?.drop();
  await pg?.stop();
});

describeRepositoryContract<DeviceRepoSubject>('DeviceRepository', {
  // describeRepositoryContract always registers the [memory] run too; it is cheap, so the contract lane repeats it.
  memory: () => Promise.resolve({ repo: new InMemoryDeviceRepository(), tx: (fn) => fn({} as TxHandle) }),
  postgres: () => {
    const prisma = createPrismaClient(schema.runtimeUrl, { max: 2, schema: schema.schema });
    const uow = new PrismaUnitOfWork(prisma, { consumed: new PgConsumedEvents(prisma), processed: new PgProcessedCommands(prisma), clock: new SystemClock() });
    const subject: DeviceRepoSubject = {
      repo: new PgDeviceRepository(prisma),
      tx: async (fn) => {
        const out = await uow.run(fn);
        if (out.kind !== 'ran') throw new Error(`unit of work ${out.kind}`);
        return out.value;
      },
    };
    return Promise.resolve({ subject, dispose: () => prisma.$disconnect() });
  },
}, deviceRepositoryCases);
```

`v2/services/phone/test/contracts/doctor-attestation.pg.contract.spec.ts`:

```ts
// v2/services/phone/test/contracts/doctor-attestation.pg.contract.spec.ts
import { join } from 'node:path';
import { SystemClock } from '@jeeta/kernel';
import { InMemoryAuditLog, type TxHandle } from '@jeeta/persistence';
import { PgAuditLog, PgConsumedEvents, PgProcessedCommands, PrismaUnitOfWork } from '@jeeta/persistence-pg';
import { createTestSchema, describeRepositoryContract, requireDocker, startPostgres, type PgContainer, type TestSchema } from '@jeeta/test-kit';
import { createPrismaClient } from '../../src/adapters/outbound/persistence/prisma-client';
import { PgDoctorAttestationRepository } from '../../src/adapters/outbound/persistence/doctor-attestation.repository.pg';
import { InMemoryDoctorAttestationRepository } from '../fakes/in-memory-doctor-attestation.repository.fake';
import { doctorAttestationCases, type AttestationSubject } from './doctor-attestation.contract';

let pg: PgContainer;
let schema: TestSchema;
beforeAll(async () => {
  await requireDocker();
  pg = await startPostgres();
  schema = await createTestSchema(pg, { service: 'phone', serviceDir: join(__dirname, '..', '..') });
}, 120_000);
afterAll(async () => {
  await schema?.drop();
  await pg?.stop();
});

describeRepositoryContract<AttestationSubject>('DoctorAttestationRepository', {
  // describeRepositoryContract always registers the [memory] run too; it is cheap, so the contract lane repeats it.
  memory: () => {
    const memoryAudit = new InMemoryAuditLog();
    return Promise.resolve({ repo: new InMemoryDoctorAttestationRepository(() => memoryAudit.entries()), append: (e) => memoryAudit.append({} as TxHandle, e) });
  },
  postgres: () => {
    const prisma = createPrismaClient(schema.runtimeUrl, { max: 2, schema: schema.schema });
    const uow = new PrismaUnitOfWork(prisma, { consumed: new PgConsumedEvents(prisma), processed: new PgProcessedCommands(prisma), clock: new SystemClock() });
    const audit = new PgAuditLog(prisma);
    const subject: AttestationSubject = {
      repo: new PgDoctorAttestationRepository(prisma),
      append: async (e) => {
        const out = await uow.run((tx) => audit.append(tx, e));
        if (out.kind !== 'ran') throw new Error(`unit of work ${out.kind}`);
      },
    };
    return Promise.resolve({ subject, dispose: () => prisma.$disconnect() });
  },
}, doctorAttestationCases);
```

- [ ] **Step 2: Run them and see them fail**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.contract.config.cjs test/contracts/device-repository.pg.contract.spec.ts test/contracts/doctor-attestation.pg.contract.spec.ts`
Expected: FAIL, two suites, with `Cannot find module '../../src/adapters/outbound/persistence/device.repository.pg'` and `Cannot find module '../../src/adapters/outbound/persistence/doctor-attestation.repository.pg'`.

- [ ] **Step 3: Implement**

`v2/services/phone/src/adapters/outbound/persistence/device.repository.pg.ts`:

```ts
// v2/services/phone/src/adapters/outbound/persistence/device.repository.pg.ts
import type { TxHandle } from '@jeeta/persistence';
import { txOf, type SqlClient } from '@jeeta/persistence-pg';
import type { DeviceMode, DeviceState } from '@jeeta/contracts';
import type { DeviceRecord, DeviceRepository } from '../../../application/ports/device.repository.port';

const COLUMNS = '"id", "tenantId", "serial", "model", "androidVersion", "label", "mode", "modeChangedAt", "modeChangedBy", "lastState", "lastStateAt", "firstSeenAt"';

interface DeviceRow {
  id: string; tenantId: string; serial: string; model: string | null; androidVersion: string | null; label: string;
  mode: string; modeChangedAt: Date | null; modeChangedBy: string | null; lastState: string; lastStateAt: Date | null; firstSeenAt: Date;
}
const toRecord = (r: DeviceRow): DeviceRecord => ({ ...r, mode: r.mode as DeviceMode, lastState: r.lastState as DeviceState });

/** Raw SQL through the service's Prisma client (PrismaLike, contracts §3.4); every statement carries "tenantId"
 *  (spec §13.2 rule 6). The CHECK constraints of the baseline guard the enum columns. */
export class PgDeviceRepository implements DeviceRepository {
  constructor(private readonly db: SqlClient) {}

  async get(tenantId: string, id: string): Promise<DeviceRecord | null> {
    const rows = await this.db.$queryRawUnsafe<DeviceRow[]>(`SELECT ${COLUMNS} FROM "devices" WHERE "tenantId" = $1 AND "id" = $2`, tenantId, id);
    return rows[0] ? toRecord(rows[0]) : null;
  }

  async findBySerial(tenantId: string, serial: string): Promise<DeviceRecord | null> {
    const rows = await this.db.$queryRawUnsafe<DeviceRow[]>(`SELECT ${COLUMNS} FROM "devices" WHERE "tenantId" = $1 AND "serial" = $2`, tenantId, serial);
    return rows[0] ? toRecord(rows[0]) : null;
  }

  async list(tenantId: string): Promise<DeviceRecord[]> {
    const rows = await this.db.$queryRawUnsafe<DeviceRow[]>(`SELECT ${COLUMNS} FROM "devices" WHERE "tenantId" = $1 ORDER BY "firstSeenAt", "id"`, tenantId);
    return rows.map(toRecord);
  }

  async insertSeen(tx: TxHandle, d: Omit<DeviceRecord, 'mode' | 'modeChangedAt' | 'modeChangedBy'>): Promise<'inserted' | 'exists'> {
    const n = await txOf<SqlClient>(tx).$executeRawUnsafe(
      `INSERT INTO "devices" ("id", "tenantId", "serial", "model", "androidVersion", "label", "lastState", "lastStateAt", "firstSeenAt", "updatedAt")
       VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $9) ON CONFLICT ("tenantId", "serial") DO NOTHING`,
      d.id, d.tenantId, d.serial, d.model, d.androidVersion, d.label, d.lastState, d.lastStateAt, d.firstSeenAt);
    return n === 1 ? 'inserted' : 'exists';
  }

  async setMode(tx: TxHandle, tenantId: string, id: string, mode: DeviceMode, by: string, at: Date): Promise<boolean> {
    const n = await txOf<SqlClient>(tx).$executeRawUnsafe(
      `UPDATE "devices" SET "mode" = $3, "modeChangedAt" = $4, "modeChangedBy" = $5, "updatedAt" = $4 WHERE "tenantId" = $1 AND "id" = $2`,
      tenantId, id, mode, at, by);
    return n === 1;
  }

  async recordState(tx: TxHandle, tenantId: string, id: string, state: DeviceState, at: Date): Promise<void> {
    await txOf<SqlClient>(tx).$executeRawUnsafe(
      `UPDATE "devices" SET "lastState" = $3, "lastStateAt" = $4, "updatedAt" = $4 WHERE "tenantId" = $1 AND "id" = $2`,
      tenantId, id, state, at);
  }
}
```

`v2/services/phone/src/adapters/outbound/persistence/doctor-attestation.repository.pg.ts`:

```ts
// v2/services/phone/src/adapters/outbound/persistence/doctor-attestation.repository.pg.ts
import type { SqlClient } from '@jeeta/persistence-pg';
import { isAttestedCheckId, type Attestation } from '../../../domain/doctor/attestation';
import type { DoctorAttestationRepository } from '../../../application/ports/doctor-attestation.repository.port';

/** The newest DOCTOR_ATTESTED audit row per item (D244). Rows with an unknown item or answer are ignored; the answer is
 *  filtered in SQL so that a newer invalid row never hides an older valid one (same as the in-memory fake). */
export class PgDoctorAttestationRepository implements DoctorAttestationRepository {
  constructor(private readonly db: SqlClient) {}

  async latest(tenantId: string): Promise<ReadonlyMap<string, Attestation>> {
    const rows = await this.db.$queryRawUnsafe<Array<{ check: string | null; answer: string | null; at: Date }>>(
      `SELECT DISTINCT ON ("detail"->>'check') "detail"->>'check' AS "check", "detail"->>'answer' AS "answer", "at"
         FROM "audit_log"
        WHERE "tenantId" = $1 AND "action" = 'DOCTOR_ATTESTED' AND "detail"->>'answer' IN ('yes', 'no')
        ORDER BY "detail"->>'check', "at" DESC, "id" DESC`, tenantId);
    const out = new Map<string, Attestation>();
    for (const r of rows) {
      if (r.check && isAttestedCheckId(r.check) && (r.answer === 'yes' || r.answer === 'no')) out.set(r.check, { check: r.check, answer: r.answer, at: r.at });
    }
    return out;
  }
}
```

- [ ] **Step 4: Run them and see them pass**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.contract.config.cjs test/contracts/device-repository.pg.contract.spec.ts test/contracts/doctor-attestation.pg.contract.spec.ts`
Expected: `Tests: 8 passed, 8 total` (each suite runs its cases `[memory]` and `[postgres]`: 3 + 3 and 1 + 1).

- [ ] **Step 5: Commit**

```bash
git add v2/services/phone/src/adapters/outbound/persistence/device.repository.pg.ts \
  v2/services/phone/src/adapters/outbound/persistence/doctor-attestation.repository.pg.ts \
  v2/services/phone/test/contracts/device-repository.pg.contract.spec.ts v2/services/phone/test/contracts/doctor-attestation.pg.contract.spec.ts \
  && git commit -m "feat(v2-phone): add the Postgres device and attestation repositories"
```

### Task 12: `DeviceMonitor` — device liveness in the application layer

**Files:**
- Create: `v2/services/phone/src/application/device/device-monitor.ts`
- Test: `v2/services/phone/src/application/device/device-monitor.spec.ts`

**Interfaces:**
- Consumes: `Clock`, `IdGenerator`, `FakeClock`, `SequenceIdGenerator` from `@jeeta/kernel` (plan 01a); `DeviceStateChangedSchema`, `makeEvent('phone.device-state-changed', data, meta)`, `AdbPort`, `AdbResult`, `AdbDeviceEntry`, `DeviceState` from `@jeeta/contracts` (plan 01a; the event's data schema is contracts §6.5(d)); `EventSink`, `UnitOfWork`, `InMemoryUnitOfWork`, `RecordingEventSink` from `@jeeta/persistence` (plan 01b, contracts §3.4); the parsers and markers (Task 3), `deriveDeviceState`, `chooseActiveSerial`, `ChargingTracker` (Task 4); `DeviceRepository`, `DeviceTrackerListener`, `LogPort` (Task 6); `FakeAdb`, `DUMPS`, `InMemoryDeviceRepository` (Tasks 3, 6).
- Produces: `VITALS_CALL_TIMEOUT_MS = 900`, `SLOW_VITALS_EVERY_TICKS = 5`, `CONNECTIVITY_EVERY_TICKS = 30`, `MAX_PENDING_TRANSITIONS = 50`; `interface DeviceSnapshot { deviceId; serial; model; androidVersion; trackerConnected; adbState; state; stateReason; stateSince; booted; roundTripFailures; adbRoundTripMs; battery; thermalStatus; notChargingForMs; screenOn; foregroundPackage; connectivity; observedAt }`; `interface VitalsSample { deviceId: string; battery: BatteryReading; thermalStatus: PhoneThermalStatus | null; notChargingForMs: number }`; `interface DeviceMonitorObserver { onActiveDevice(deviceId: string, serial: string): void; onVitals(sample: VitalsSample): void }`; `interface DeviceMonitorDeps { tenantId; configuredSerial; clock; ids; adb; devices; uow; events; log; observer }`; `class DeviceMonitor implements DeviceTrackerListener { snapshot(): DeviceSnapshot | null; loadKnown(): Promise<boolean>; onConnection(connected, error); onDevices(devices); tick(signal: AbortSignal): Promise<void> }`.

Memory first (spec §6.4): the snapshot changes the moment the tracker reports a new list, so `phone.device` turns
red on its next 1 s evaluation even while Postgres is down; the `devices` row and the
`phone.device-state-changed` event are written in one unit of work by the next `tick()` that reaches the database
(at most `MAX_PENDING_TRANSITIONS` kept, oldest dropped first). Every call is a read-only `exec-out` with a 900 ms
timeout and no lease guard: no UI automation, nothing that would touch an app before the risk acceptance. The
sub-cadences are Contract addition C7.

- [ ] **Step 1: Write the failing test**

`v2/services/phone/src/application/device/device-monitor.spec.ts`:

```ts
// v2/services/phone/src/application/device/device-monitor.spec.ts
import { FakeClock, SequenceIdGenerator } from '@jeeta/kernel';
import { DeviceStateChangedSchema, type AdbDeviceEntry } from '@jeeta/contracts';
import { InMemoryUnitOfWork, RecordingEventSink } from '@jeeta/persistence';
import { DUMPS, FakeAdb } from '../../../test/fakes/fake-adb.fake';
import { InMemoryDeviceRepository } from '../../../test/fakes/in-memory-device.repository.fake';
import { DeviceMonitor, type VitalsSample } from './device-monitor';

const TENANT = '01900000-0000-7000-8000-000000000001';
const SIGNAL = new AbortController().signal;

function deviceAnswers(over: { boot?: string; level?: number; status?: number } = {}) {
  return (args: readonly string[]): string => {
    const cmd = args.join(' ');
    if (cmd === 'getprop sys.boot_completed') return over.boot ?? '1\n';
    if (cmd === 'getprop ro.product.model') return 'Test Phone\n';
    if (cmd === 'getprop ro.build.version.release') return '16\n';
    if (cmd === 'dumpsys battery') return DUMPS.battery({ level: over.level ?? 80, status: over.status ?? 2, usb: true });
    if (cmd === 'dumpsys deviceidle') return DUMPS.deviceidle(true);
    if (cmd === 'dumpsys thermalservice') return DUMPS.thermal(1);
    if (cmd === 'dumpsys window displays') return DUMPS.window('com.example.launcher/.Home');
    if (cmd === 'dumpsys connectivity') return DUMPS.connectivity(100, 'WIFI');
    return '';
  };
}

function setup(opts: { configuredSerial?: string | null } = {}) {
  const clock = new FakeClock('2026-10-02T09:00:00.000Z');
  const ids = new SequenceIdGenerator(clock);
  const adb = new FakeAdb(deviceAnswers());
  const devices = new InMemoryDeviceRepository();
  const events = new RecordingEventSink();
  const active: string[] = [];
  const vitals: VitalsSample[] = [];
  const monitor = new DeviceMonitor({
    tenantId: TENANT, configuredSerial: opts.configuredSerial ?? null, clock, ids, adb, devices, uow: new InMemoryUnitOfWork(), events,
    log: { info: () => undefined, warn: () => undefined, error: () => undefined },
    observer: { onActiveDevice: (id) => active.push(id), onVitals: (v) => vitals.push(v) },
  });
  return { clock, adb, devices, events, active, vitals, monitor };
}
const listed = (serial: string, state: AdbDeviceEntry['state']): AdbDeviceEntry[] => [{ serial, state, model: null }];

describe('DeviceMonitor', () => {
  it('adopts the first device, becomes ready after a booted round trip, and persists each transition as an event', async () => {
    const t = setup();
    await t.monitor.loadKnown();
    t.monitor.onConnection(true, null);
    t.monitor.onDevices(listed('SER-A', 'device'));
    expect(t.monitor.snapshot()).toMatchObject({ serial: 'SER-A', state: 'online', stateReason: 'BOOTING', trackerConnected: true });
    await t.monitor.tick(SIGNAL);
    expect(t.monitor.snapshot()).toMatchObject({ state: 'ready', model: 'Test Phone', androidVersion: '16', screenOn: true, thermalStatus: 'light', foregroundPackage: 'com.example.launcher', connectivity: 'wifi' });
    const changes = t.events.ofType('phone.device-state-changed').map((e) => DeviceStateChangedSchema.parse(e.data));
    expect(changes.map((c) => [c.from, c.to])).toEqual([['absent', 'online'], ['online', 'ready']]);
    const row = await t.devices.findBySerial(TENANT, 'SER-A');
    expect(row).toMatchObject({ id: t.active[0], lastState: 'ready', mode: 'PAUSED', model: 'Test Phone' });
    expect(t.active).toHaveLength(1);
  });

  it('every call it makes is a read-only exec-out without a lease guard (no UI automation in plan 05)', async () => {
    const t = setup();
    await t.monitor.loadKnown();
    t.monitor.onConnection(true, null);
    t.monitor.onDevices(listed('SER-A', 'device'));
    for (let i = 0; i < 31; i++) await t.monitor.tick(SIGNAL);
    expect(t.adb.calls.length).toBeGreaterThan(60);
    expect(t.adb.calls.every((c) => !c.guarded && ['getprop', 'dumpsys'].includes(c.args[0] ?? ''))).toBe(true);
    expect(t.adb.calls.filter((c) => c.args.join(' ') === 'dumpsys connectivity')).toHaveLength(2);   // ticks 1 and 31
    expect(t.adb.calls.filter((c) => c.args.join(' ') === 'dumpsys deviceidle')).toHaveLength(7);     // ticks 1, 6, …, 31
  });

  it('an unplugged phone is absent at once (no tick needed) and the change is written on the next tick', async () => {
    const t = setup();
    await t.monitor.loadKnown();
    t.monitor.onConnection(true, null);
    t.monitor.onDevices(listed('SER-A', 'device'));
    await t.monitor.tick(SIGNAL);
    t.monitor.onDevices([]);
    expect(t.monitor.snapshot()).toMatchObject({ state: 'absent', stateReason: 'NOT_LISTED', adbRoundTripMs: null });
    await t.monitor.tick(SIGNAL);
    expect(t.events.ofType('phone.device-state-changed').map((e) => DeviceStateChangedSchema.parse(e.data).to)).toEqual(['online', 'ready', 'absent']);
  });

  it('unauthorized: no vitals are read', async () => {
    const t = setup();
    await t.monitor.loadKnown();
    t.monitor.onConnection(true, null);
    t.monitor.onDevices(listed('SER-A', 'unauthorized'));
    await t.monitor.tick(SIGNAL);
    expect(t.monitor.snapshot()?.state).toBe('unauthorized');
    expect(t.adb.calls).toHaveLength(0);
  });

  it('keeps supervising while the database is down and writes the transitions in order when it is back', async () => {
    const t = setup();
    t.devices.down = true;
    expect(await t.monitor.loadKnown()).toBe(false);
    t.monitor.onConnection(true, null);
    t.monitor.onDevices(listed('SER-A', 'device'));
    await t.monitor.tick(SIGNAL);
    t.monitor.onDevices(listed('SER-A', 'offline'));
    await t.monitor.tick(SIGNAL);
    expect(t.monitor.snapshot()?.state).toBe('offline');
    expect(t.events.events()).toHaveLength(0);
    t.devices.down = false;
    await t.monitor.tick(SIGNAL);
    expect(t.events.ofType('phone.device-state-changed').map((e) => DeviceStateChangedSchema.parse(e.data).to)).toEqual(['online', 'ready', 'offline']);
  });

  it('a known device keeps its stored id; another serial is ignored', async () => {
    const t = setup();
    await t.devices.insertSeen({} as never, { id: '01900000-0000-7000-8000-0000000000aa', tenantId: TENANT, serial: 'SER-OLD', model: null, androidVersion: null, label: 'Old', lastState: 'absent', lastStateAt: null, firstSeenAt: new Date('2026-01-01T00:00:00Z') });
    await t.monitor.loadKnown();
    t.monitor.onConnection(true, null);
    t.monitor.onDevices([{ serial: 'SER-NEW', state: 'device', model: null }, { serial: 'SER-OLD', state: 'device', model: null }]);
    expect(t.active).toEqual(['01900000-0000-7000-8000-0000000000aa']);
    await t.monitor.tick(SIGNAL);
    expect(t.adb.calls.every((c) => c.serial === 'SER-OLD')).toBe(true);
    expect(await t.devices.findBySerial(TENANT, 'SER-NEW')).toBeNull();
  });

  it('reports the battery as a vitals sample with notChargingForMs on the monotonic clock', async () => {
    const t = setup();
    t.adb.setHandler(deviceAnswers({ level: 50, status: 3 }));
    await t.monitor.loadKnown();
    t.monitor.onConnection(true, null);
    t.monitor.onDevices(listed('SER-A', 'device'));
    await t.monitor.tick(SIGNAL);
    await t.clock.advance(301_000);
    await t.monitor.tick(SIGNAL);
    expect(t.vitals.at(-1)).toMatchObject({ battery: { pct: 50, plugged: true, charging: false }, notChargingForMs: 301_000 });
  });

  it('three failed round trips make a listed device online-not-ready', async () => {
    const t = setup();
    await t.monitor.loadKnown();
    t.monitor.onConnection(true, null);
    t.monitor.onDevices(listed('SER-A', 'device'));
    await t.monitor.tick(SIGNAL);
    t.adb.setHandler((args) => (args[1] === 'sys.boot_completed' ? { error: 'TIMEOUT' } : deviceAnswers()(args)));
    for (let i = 0; i < 3; i++) await t.monitor.tick(SIGNAL);
    expect(t.monitor.snapshot()).toMatchObject({ state: 'online', stateReason: 'ROUND_TRIP_FAILING', roundTripFailures: 3 });
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/application/device`
Expected: FAIL with `Cannot find module './device-monitor' from 'src/application/device/device-monitor.spec.ts'`.

- [ ] **Step 3: Implement**

`v2/services/phone/src/application/device/device-monitor.ts`:

```ts
// v2/services/phone/src/application/device/device-monitor.ts
import type { Clock, IdGenerator } from '@jeeta/kernel';
import { makeEvent, type AdbDeviceEntry, type AdbPort, type AdbResult, type DeviceState } from '@jeeta/contracts';
import type { EventSink, UnitOfWork } from '@jeeta/persistence';
import { parseBatteryDump, type BatteryReading } from '../../domain/device/battery';
import { ChargingTracker } from '../../domain/device/charging';
import { parseConnectivity, type PhoneConnectivity } from '../../domain/device/connectivity';
import { chooseActiveSerial, deriveDeviceState } from '../../domain/device/device-state';
import { parseForegroundPackage } from '../../domain/device/foreground';
import { BATTERY_MARKER, CONNECTIVITY_MARKER, DEVICEIDLE_SCREEN_MARKER, THERMAL_MARKER, WINDOW_FOCUS_MARKER } from '../../domain/device/markers';
import { parseScreenOn } from '../../domain/device/screen';
import { parseThermalStatus, type PhoneThermalStatus } from '../../domain/device/thermal';
import type { DeviceRecord, DeviceRepository } from '../ports/device.repository.port';
import type { DeviceTrackerListener } from '../ports/device-tracker.port';
import type { LogPort } from '../ports/log.port';

/** Sampler timeout < the 1 s cadence (D74). */
export const VITALS_CALL_TIMEOUT_MS = 900;
/** Sub-cadences of the 1 s phone.device-watch ticker (Contract addition of plan 05): round trip and battery every
 *  tick (spec §9.1 K1 "pil"); screen, thermal status and foreground package every 5th; connectivity every 30th. */
export const SLOW_VITALS_EVERY_TICKS = 5;
export const CONNECTIVITY_EVERY_TICKS = 30;
/** Transitions waiting for the database (the phone must keep supervising while Postgres is down, spec §6.4). */
export const MAX_PENDING_TRANSITIONS = 50;

export interface DeviceSnapshot {
  deviceId: string;
  serial: string;
  model: string | null;
  androidVersion: string | null;
  trackerConnected: boolean;
  adbState: AdbDeviceEntry['state'] | null;
  state: DeviceState;
  stateReason: string | null;
  stateSince: Date;
  booted: boolean | null;
  roundTripFailures: number;
  adbRoundTripMs: number | null;
  battery: BatteryReading | null;
  thermalStatus: PhoneThermalStatus | null;
  notChargingForMs: number;
  screenOn: boolean | null;
  foregroundPackage: string | null;
  connectivity: PhoneConnectivity;
  observedAt: Date;
}

export interface VitalsSample { deviceId: string; battery: BatteryReading; thermalStatus: PhoneThermalStatus | null; notChargingForMs: number }

/** Composition implements this: it defines the device-subject checks and records the battery push samples. */
export interface DeviceMonitorObserver {
  onActiveDevice(deviceId: string, serial: string): void;
  onVitals(sample: VitalsSample): void;
}

export interface DeviceMonitorDeps {
  tenantId: string;
  configuredSerial: string | null;
  clock: Clock;
  ids: IdGenerator;
  adb: AdbPort;
  devices: DeviceRepository;
  uow: UnitOfWork;
  events: EventSink;
  log: LogPort;
  observer: DeviceMonitorObserver;
}

interface PendingTransition { deviceId: string; serial: string; from: DeviceState | null; to: DeviceState; reason: string | null; at: Date }

/** The phone's device liveness (spec §7.5 "Kalp atışı alanları", §9.1 K1): the state comes from the adb device
 *  tracker (push), the vitals from read-only `exec-out` calls on a 1 s tick. Memory first: the snapshot is updated at
 *  once; the devices row and the phone.device-state-changed event are written by `tick()` when the database answers. */
export class DeviceMonitor implements DeviceTrackerListener {
  private knownLoaded = false;
  private known: DeviceRecord[] = [];
  private listed: ReadonlyArray<AdbDeviceEntry> = [];
  private active: { id: string; serial: string; persisted: boolean } | null = null;
  private snap: DeviceSnapshot | null = null;
  private pending: PendingTransition[] = [];
  private readonly charging = new ChargingTracker();
  private readonly warnedSerials = new Set<string>();
  private trackerUp = false;
  private tickNo = 0;
  private identityRead = false;

  constructor(private readonly deps: DeviceMonitorDeps) {}

  snapshot(): DeviceSnapshot | null {
    return this.snap;
  }

  /** Device rows of the tenant (best effort; retried on every tick until it succeeds). */
  async loadKnown(): Promise<boolean> {
    try {
      this.known = await this.deps.devices.list(this.deps.tenantId);
      this.knownLoaded = true;
    } catch (e) {
      this.deps.log.warn('device rows not loaded yet', { err: String(e) });
      return false;
    }
    const serial = chooseActiveSerial({ configured: this.deps.configuredSerial, known: this.known, listed: this.listed });
    const row = serial ? this.known.find((d) => d.serial === serial) : undefined;
    if (row && (!this.active || this.active.id !== row.id)) this.adopt(row.id, row.serial, true);
    return true;
  }

  onConnection(connected: boolean, error: string | null): void {
    this.trackerUp = connected;
    if (!connected) this.deps.log.warn('adb device tracker disconnected', { error });
    if (this.snap) this.snap = { ...this.snap, trackerConnected: connected, observedAt: this.deps.clock.wallNow() };
  }

  onDevices(devices: ReadonlyArray<AdbDeviceEntry>): void {
    this.listed = devices;
    if (!this.active) {
      const serial = chooseActiveSerial({ configured: this.deps.configuredSerial, known: this.known, listed: devices });
      if (serial) {
        const row = this.known.find((d) => d.serial === serial);
        this.adopt(row?.id ?? this.deps.ids.next(), serial, row !== undefined);
      }
    }
    for (const d of devices) {
      if (this.active && d.serial !== this.active.serial && !this.warnedSerials.has(d.serial)) {
        this.warnedSerials.add(d.serial);
        this.deps.log.warn('ignoring a second adb device (not PHONE_DEVICE_SERIAL / not the known device)', { state: d.state });
      }
    }
    if (this.active) {
      const entry = devices.find((d) => d.serial === this.active?.serial);
      this.recompute({ adbState: entry?.state ?? null });
    }
  }

  /** One run of the 1 s phone.device-watch ticker. */
  async tick(signal: AbortSignal): Promise<void> {
    this.tickNo += 1;
    if (!this.knownLoaded) await this.loadKnown();
    const a = this.active;
    if (a && this.snap?.adbState === 'device' && !signal.aborted) {
      if (!this.identityRead) await this.readIdentity(a.serial);
      await this.sampleRoundTrip(a.serial);
      await this.sampleBattery(a.id, a.serial);
      if (this.tickNo % SLOW_VITALS_EVERY_TICKS === 1) await this.sampleSlow(a.serial);
      if (this.tickNo % CONNECTIVITY_EVERY_TICKS === 1) await this.sampleConnectivity(a.serial);
      this.recompute({});
    }
    await this.flushPending();
  }

  private adopt(id: string, serial: string, persisted: boolean): void {
    this.active = { id, serial, persisted };
    const now = this.deps.clock.wallNow();
    const prev = this.snap;
    this.snap = {
      deviceId: id, serial, model: prev?.model ?? null, androidVersion: prev?.androidVersion ?? null,
      trackerConnected: this.trackerUp, adbState: prev?.adbState ?? null, state: prev?.state ?? 'absent',
      stateReason: prev?.stateReason ?? 'NOT_LISTED', stateSince: prev?.stateSince ?? now, booted: prev?.booted ?? null,
      roundTripFailures: prev?.roundTripFailures ?? 0, adbRoundTripMs: prev?.adbRoundTripMs ?? null, battery: prev?.battery ?? null,
      thermalStatus: prev?.thermalStatus ?? null, notChargingForMs: prev?.notChargingForMs ?? 0, screenOn: prev?.screenOn ?? null,
      foregroundPackage: prev?.foregroundPackage ?? null, connectivity: prev?.connectivity ?? 'unknown', observedAt: now,
    };
    this.pending = this.pending.map((p) => ({ ...p, deviceId: id }));
    this.deps.observer.onActiveDevice(id, serial);
  }

  private recompute(change: Partial<Pick<DeviceSnapshot, 'adbState'>>): void {
    const s = this.snap;
    if (!s) return;
    const adbState = 'adbState' in change ? (change.adbState ?? null) : s.adbState;
    const booted = adbState === 'device' ? s.booted : null;
    const { state, reason } = deriveDeviceState({ adbState, booted, roundTripFailures: adbState === 'device' ? s.roundTripFailures : 0 });
    const now = this.deps.clock.wallNow();
    const changed = state !== s.state;
    this.snap = {
      ...s, trackerConnected: this.trackerUp, adbState, booted, state, stateReason: reason,
      stateSince: changed ? now : s.stateSince, observedAt: now,
      ...(adbState === 'device' ? {} : { roundTripFailures: 0, adbRoundTripMs: null }),
    };
    if (changed) {
      if (this.pending.length >= MAX_PENDING_TRANSITIONS) this.pending.shift();
      this.pending.push({ deviceId: s.deviceId, serial: s.serial, from: s.state, to: state, reason, at: now });
    }
  }

  private async exec(serial: string, args: readonly string[], successMarker: string | RegExp | null): Promise<AdbResult> {
    return this.deps.adb.execOut({ serial, args, timeoutMs: VITALS_CALL_TIMEOUT_MS, successMarker }, null);
  }

  private async readIdentity(serial: string): Promise<void> {
    const model = await this.exec(serial, ['getprop', 'ro.product.model'], null);
    const version = await this.exec(serial, ['getprop', 'ro.build.version.release'], null);
    if (model.ok && version.ok && this.snap) {
      this.snap = { ...this.snap, model: model.text.trim() || null, androidVersion: version.text.trim() || null };
      this.identityRead = true;
    }
  }

  private async sampleRoundTrip(serial: string): Promise<void> {
    const r = await this.exec(serial, ['getprop', 'sys.boot_completed'], null);
    if (!this.snap) return;
    if (r.ok || r.code === 'MARKER_MISSING') {
      // An empty answer (MARKER_MISSING) is still an answer: the device replied, it has not finished booting.
      this.snap = { ...this.snap, booted: r.ok && r.text.trim() === '1', roundTripFailures: 0, adbRoundTripMs: r.durationMs };
    } else {
      this.snap = { ...this.snap, roundTripFailures: this.snap.roundTripFailures + 1, adbRoundTripMs: null };
    }
  }

  private async sampleBattery(deviceId: string, serial: string): Promise<void> {
    const r = await this.exec(serial, ['dumpsys', 'battery'], BATTERY_MARKER);
    const reading = r.ok ? parseBatteryDump(r.text) : null;
    if (!reading || !this.snap) return;
    const notChargingForMs = this.charging.observe(reading, this.deps.clock.monotonicMs());
    this.snap = { ...this.snap, battery: reading, notChargingForMs };
    this.deps.observer.onVitals({ deviceId, battery: reading, thermalStatus: this.snap.thermalStatus, notChargingForMs });
  }

  private async sampleSlow(serial: string): Promise<void> {
    const idle = await this.exec(serial, ['dumpsys', 'deviceidle'], DEVICEIDLE_SCREEN_MARKER);
    const thermal = await this.exec(serial, ['dumpsys', 'thermalservice'], THERMAL_MARKER);
    const window = await this.exec(serial, ['dumpsys', 'window', 'displays'], WINDOW_FOCUS_MARKER);
    if (!this.snap) return;
    this.snap = {
      ...this.snap,
      screenOn: idle.ok ? parseScreenOn(idle.text) : null,
      thermalStatus: thermal.ok ? parseThermalStatus(thermal.text) : null,
      foregroundPackage: window.ok ? parseForegroundPackage(window.text).packageName : null,
    };
  }

  private async sampleConnectivity(serial: string): Promise<void> {
    const r = await this.exec(serial, ['dumpsys', 'connectivity'], CONNECTIVITY_MARKER);
    if (!this.snap) return;
    this.snap = { ...this.snap, connectivity: (r.ok ? parseConnectivity(r.text) : null) ?? 'unknown' };
  }

  /** Writes the queued transitions in order: the device row (inserted on first sight) and one
   *  phone.device-state-changed event each, in one transaction per transition. Stops at the first failure. */
  private async flushPending(): Promise<void> {
    while (this.pending.length > 0 && this.active) {
      const t = this.pending[0];
      if (!t) return;
      const a = this.active;
      try {
        await this.deps.uow.run(async (tx) => {
          if (!a.persisted) {
            const inserted = await this.deps.devices.insertSeen(tx, {
              id: a.id, tenantId: this.deps.tenantId, serial: a.serial, model: this.snap?.model ?? null,
              androidVersion: this.snap?.androidVersion ?? null, label: this.snap?.model ?? 'Android device',
              lastState: t.to, lastStateAt: t.at, firstSeenAt: t.at,
            });
            if (inserted === 'exists') {
              const row = await this.deps.devices.findBySerial(this.deps.tenantId, a.serial);
              if (row && row.id !== a.id) a.id = row.id;
            }
          }
          await this.deps.devices.recordState(tx, this.deps.tenantId, a.id, t.to, t.at);
          const event = makeEvent('phone.device-state-changed',
            { deviceId: a.id, serial: a.serial, from: t.from, to: t.to, reason: t.reason, at: t.at.toISOString() },
            { id: this.deps.ids.next(), occurredAt: this.deps.clock.wallNowIso(), tenantId: this.deps.tenantId,
              correlationId: this.deps.ids.next(), causationId: null, actor: { kind: 'system', id: 'phone:device-watch' } });
          await this.deps.events.emit(tx, [event]);
        });
      } catch (e) {
        this.deps.log.warn('device state not persisted yet; will retry', { err: String(e), to: t.to });
        return;
      }
      if (!a.persisted) {
        a.persisted = true;
        if (this.snap && this.snap.deviceId !== a.id) {
          this.snap = { ...this.snap, deviceId: a.id };
          this.deps.observer.onActiveDevice(a.id, a.serial);
        }
      }
      this.pending.shift();
    }
  }
}
```

- [ ] **Step 4: Run it and see it pass**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/application/device`
Expected: `Tests: 8 passed, 8 total`.

- [ ] **Step 5: Commit**

```bash
git add v2/services/phone/src/application/device && git commit -m "feat(v2-phone): supervise the phone from the device tracker and a 1 s vitals tick"
```

### Task 13: Use cases — `q.devices`, retention and doctor

**Files:**
- Create: `v2/services/phone/src/application/use-cases/list-devices.use-case.ts`, `prune-retention.use-case.ts`, `run-doctor.use-case.ts` (all under `v2/services/phone/src/application/use-cases/`)
- Test: `v2/services/phone/src/application/use-cases/list-devices.use-case.spec.ts`, `prune-retention.use-case.spec.ts`, `run-doctor.use-case.spec.ts`

**Interfaces:**
- Consumes: `DeviceView`, `PhoneDevicesResponseSchema`, `RpcResponse<'v2.phone.q.devices'>`, `AppError`, `Actor`, `AdbErrorCode`, `LeaseGuard`, `PHONE_LIMITS` (`attestationMaxAgeMs`) from `@jeeta/contracts` (plan 01a, contracts §6.5(c), (h)); `domainError`, `ok`, `err`, `Result`, `Clock`, `IdGenerator`, `FakeClock`, `SequenceIdGenerator` from `@jeeta/kernel`; `AuditLog`, `UnitOfWork`, `ConsumedEvents`, `ProcessedCommands`, `AUDIT_LOG_RETENTION_MS`, `CONSUMED_EVENTS_RETENTION_MS`, `PROCESSED_COMMANDS_RETENTION_MS`, `InMemoryAuditLog`, `InMemoryConsumedEvents`, `InMemoryProcessedCommands`, `InMemoryUnitOfWork` from `@jeeta/persistence` (plan 01b); `DeviceMonitor` (Task 12); `ADB_DOCTOR_CHECKS`, `ATTESTED_CHECK_IDS`, `ATTESTATION_QUESTIONS`, `evaluateAdbLocalhostOnly`, `evaluateFirewallRule`, `attestationStatus`, `FIREWALL_UNIT`, `NFT_RULE_PATH` (Task 7); `NOTIFICATION_DUMP_MARKER` (Task 3); `HostInspector`, `DoctorAttestationRepository`, `RiskGatePort`, `DeviceRepository` (Tasks 6, 7).
- Produces: `interface ListDevicesDeps { tenantId; monitor; devices; riskGate }`, `class ListDevicesUseCase { execute(): Promise<Result<RpcResponse<'v2.phone.q.devices'>, AppError>> }`; `interface PruneRetentionDeps`, `interface PruneReport { consumedEvents: number; processedCommands: number; auditLog: number }`, `class PruneRetentionUseCase { execute(): Promise<PruneReport> }`; `type DoctorStatus = 'OK' | 'DRIFT' | 'FIXED' | 'ATTESTED' | 'DUE' | 'ERROR'`, `interface DoctorItemResult { id; source: 'adb' | 'host' | 'attested'; status; observed; expected; fixable; due }`, `interface DoctorReport { deviceReachable; items; settingsDrift; driftedChecks; attestationsDue }`, `type AskAttestation`, `interface RunDoctorInput { serial; fix; guard; ask; actor; correlationId }`, `interface RunDoctorDeps { tenantId; clock; ids; adb; host; attestations; uow; audit; adbCallTimeoutMs }`, `class RunDoctorUseCase { execute(input): Promise<Result<DoctorReport, AppError>> }`.

`q.devices` answers the device part of `DeviceView` that plan 05 owns and reports the fields of later plans
truthfully for a phone without UI automation (`uiAutomation: 'down'`, no lease, no intents); `metaRiskAccepted`
comes from the gate. Retention (spec §11.3) prunes the shared tables this plan writes; plan 11 adds its tables.
`doctor` reads every item without a guard, writes fixes only under a guard (`PHONE_INVALID_INPUT` without one),
records each operator answer as an `audit_log` row `DOCTOR_ATTESTED`, and reports an unreachable phone as
unreachable, never as drift.

- [ ] **Step 1: Write the failing tests**

`v2/services/phone/src/application/use-cases/list-devices.use-case.spec.ts`:

```ts
// v2/services/phone/src/application/use-cases/list-devices.use-case.spec.ts
import { FakeClock, SequenceIdGenerator } from '@jeeta/kernel';
import { PhoneDevicesResponseSchema } from '@jeeta/contracts';
import { InMemoryUnitOfWork, RecordingEventSink } from '@jeeta/persistence';
import { DUMPS, FakeAdb } from '../../../test/fakes/fake-adb.fake';
import { InMemoryDeviceRepository } from '../../../test/fakes/in-memory-device.repository.fake';
import { DeviceMonitor } from '../device/device-monitor';
import { ListDevicesUseCase } from './list-devices.use-case';

const TENANT = '01900000-0000-7000-8000-000000000001';

function setup(accepted: boolean | null) {
  const clock = new FakeClock('2026-10-02T09:00:00.000Z');
  const devices = new InMemoryDeviceRepository();
  const adb = new FakeAdb((args) => (args.join(' ') === 'dumpsys battery' ? DUMPS.battery({ level: 70, status: 2, usb: true }) : args[1] === 'sys.boot_completed' ? '1' : 'x'));
  const monitor = new DeviceMonitor({
    tenantId: TENANT, configuredSerial: null, clock, ids: new SequenceIdGenerator(clock), adb, devices, uow: new InMemoryUnitOfWork(),
    events: new RecordingEventSink(), log: { info: () => undefined, warn: () => undefined, error: () => undefined },
    observer: { onActiveDevice: () => undefined, onVitals: () => undefined },
  });
  const useCase = new ListDevicesUseCase({ tenantId: TENANT, monitor, devices, riskGate: { accepted: () => accepted, lastReadAgeMs: () => 0 } });
  return { monitor, devices, useCase };
}

describe('ListDevicesUseCase (v2.phone.q.devices)', () => {
  it('no device seen yet: an empty list', async () => {
    const { useCase } = setup(null);
    expect(await useCase.execute()).toEqual({ ok: true, value: { devices: [] } });
  });

  it('answers a DeviceView that passes the contract schema, with plan 05\'s truthful defaults', async () => {
    const { monitor, useCase } = setup(false);
    await monitor.loadKnown();
    monitor.onConnection(true, null);
    monitor.onDevices([{ serial: 'SER-A', state: 'device', model: null }]);
    await monitor.tick(new AbortController().signal);
    const r = await useCase.execute();
    expect(r.ok).toBe(true);
    const body = PhoneDevicesResponseSchema.parse(r.ok ? r.value : null);
    expect(body.devices[0]).toMatchObject({
      serial: 'SER-A', state: 'ready', mode: 'PAUSED', metaRiskAccepted: false, uiAutomation: 'down', lease: null, screenClass: null,
      intents: { queued: 0, oldestQueuedAt: null, unconfirmed: 0 }, battery: { pct: 70, charging: true, plugged: true },
    });
  });

  it('the database down: COMMON_DB_UNAVAILABLE (retriable)', async () => {
    const { monitor, devices, useCase } = setup(true);
    monitor.onConnection(true, null);
    monitor.onDevices([{ serial: 'SER-A', state: 'device', model: null }]);
    devices.down = true;
    const r = await useCase.execute();
    expect(!r.ok && { code: r.error.code, retriable: r.error.retriable }).toEqual({ code: 'COMMON_DB_UNAVAILABLE', retriable: true });
  });
});
```

`v2/services/phone/src/application/use-cases/prune-retention.use-case.spec.ts`:

```ts
// v2/services/phone/src/application/use-cases/prune-retention.use-case.spec.ts
import { FakeClock } from '@jeeta/kernel';
import { InMemoryAuditLog, InMemoryConsumedEvents, InMemoryProcessedCommands } from '@jeeta/persistence';
import { PruneRetentionUseCase } from './prune-retention.use-case';

describe('PruneRetentionUseCase (spec §11.3)', () => {
  it('cuts consumed_events at 7 days, processed_commands at 30 days and audit_log at 3 years', async () => {
    const clock = new FakeClock('2026-10-02T00:00:00.000Z');
    const consumed = new InMemoryConsumedEvents();
    const processed = new InMemoryProcessedCommands();
    const audit = new InMemoryAuditLog();
    const c = jest.spyOn(consumed, 'prune');
    const p = jest.spyOn(processed, 'prune');
    const a = jest.spyOn(audit, 'prune');
    await new PruneRetentionUseCase({ tenantId: 't', clock, consumed, processed, audit }).execute();
    expect(c).toHaveBeenCalledWith('t', new Date('2026-09-25T00:00:00.000Z'));
    expect(p).toHaveBeenCalledWith('t', new Date('2026-09-02T00:00:00.000Z'));
    expect(a).toHaveBeenCalledWith('t', new Date(Date.parse('2026-10-02T00:00:00.000Z') - 94_608_000_000));
  });
});
```

`v2/services/phone/src/application/use-cases/run-doctor.use-case.spec.ts`:

```ts
// v2/services/phone/src/application/use-cases/run-doctor.use-case.spec.ts
import { FakeClock, SequenceIdGenerator } from '@jeeta/kernel';
import type { LeaseGuard } from '@jeeta/contracts';
import { InMemoryAuditLog, InMemoryUnitOfWork } from '@jeeta/persistence';
import { FakeAdb, type FakeAdbAnswer } from '../../../test/fakes/fake-adb.fake';
import { FakeHostInspector } from '../../../test/fakes/fake-host.fake';
import { InMemoryDoctorAttestationRepository } from '../../../test/fakes/in-memory-doctor-attestation.repository.fake';
import { ADBKEYBOARD_IME } from '../../domain/doctor/doctor-checks';
import { RunDoctorUseCase } from './run-doctor.use-case';

const TENANT = '01900000-0000-7000-8000-000000000001';
const GOOD: Record<string, string> = {
  'settings get global adb_allowed_connection_time': '0', 'locksettings get-disabled': 'true', 'getprop persist.sys.locale': 'en-US',
  'settings get global ota_disable_automatic_update': '1', 'settings get system screen_off_timeout': '60000',
  'settings get global stay_on_while_plugged_in': '0', 'settings get global window_animation_scale': '0',
  'settings get global transition_animation_scale': '0', 'settings get global animator_duration_scale': '0',
  'settings get global heads_up_notifications_enabled': '0',
  'pm list packages --user 0': 'package:com.whatsapp.w4b\npackage:com.whatsapp\npackage:com.instagram.android\npackage:com.instagram.lite',
  'ime list -s': `com.example.ime/.Latin\n${ADBKEYBOARD_IME}`, 'settings get secure default_input_method': 'com.example.ime/.Latin',
  'dumpsys notification p com.whatsapp.w4b': 'Current Notification Manager state:\n  AppSettings: com.whatsapp.w4b (10123) importance=DEFAULT userSet=true\n',
  'dumpsys notification p com.instagram.android': 'Current Notification Manager state:\n  AppSettings: com.instagram.android (10124) importance=DEFAULT userSet=true\n',
};

function setup(device: Record<string, string> = GOOD) {
  const clock = new FakeClock('2026-10-02T09:00:00.000Z');
  const state = { ...device };
  const adb = new FakeAdb((args): FakeAdbAnswer => {
    const cmd = args.join(' ');
    if (args[0] === 'settings' && args[1] === 'put') { state[`settings get ${args[2] ?? ''} ${args[3] ?? ''}`] = args[4] ?? ''; return ''; }
    return state[cmd] ?? '';
  });
  const audit = new InMemoryAuditLog();
  const doctor = new RunDoctorUseCase({
    tenantId: TENANT, clock, ids: new SequenceIdGenerator(clock), adb, host: new FakeHostInspector(),
    attestations: new InMemoryDoctorAttestationRepository(() => audit.entries()), uow: new InMemoryUnitOfWork(), audit, adbCallTimeoutMs: 3_000,
  });
  return { clock, adb, audit, doctor };
}
const guard: LeaseGuard = { token: 'cli:1:1', signal: new AbortController().signal, isCurrent: () => true };
const base = { serial: 'SER-A', actor: { kind: 'system', id: 'phone:cli' } as const, correlationId: '01900000-0000-7000-8000-0000000000c1' };

describe('RunDoctorUseCase (contracts §6.5(i))', () => {
  it('a correctly set up phone has no drift; never-asked attested items are due', async () => {
    const r = await setup().doctor.execute({ ...base, fix: false, guard: null, ask: null });
    expect(r.ok && { drift: r.value.settingsDrift, due: r.value.attestationsDue, reachable: r.value.deviceReachable }).toEqual({ drift: 0, due: 8, reachable: true });
  });

  it('reports drift without --fix, and fixes it under the guard with --fix (reads unguarded, writes guarded)', async () => {
    const t = setup({ ...GOOD, 'settings get system screen_off_timeout': '2147483647', 'settings get global adb_allowed_connection_time': 'null' });
    const before = await t.doctor.execute({ ...base, fix: false, guard: null, ask: null });
    expect(before.ok && before.value.driftedChecks).toEqual(['adb-auth-persistent', 'screen-timeout-60s']);
    const after = await t.doctor.execute({ ...base, fix: true, guard, ask: null });
    expect(after.ok && after.value.items.filter((i) => i.status === 'FIXED').map((i) => i.id)).toEqual(['adb-auth-persistent', 'screen-timeout-60s']);
    expect(after.ok && after.value.settingsDrift).toBe(0);
    for (const c of t.adb.calls) expect(c.guarded).toBe(c.args[1] === 'put');
  });

  it('refuses --fix without a guard', async () => {
    const r = await setup().doctor.execute({ ...base, fix: true, guard: null, ask: null });
    expect(!r.ok && r.error.code).toBe('PHONE_INVALID_INPUT');
  });

  it('an unreachable phone is reported as unreachable, never as drift', async () => {
    const t = setup();
    t.adb.setHandler(() => ({ error: 'DEVICE_NOT_FOUND' }));
    const r = await t.doctor.execute({ ...base, fix: false, guard: null, ask: null });
    expect(r.ok && r.value.deviceReachable).toBe(false);
    expect(r.ok && r.value.items.filter((i) => i.source === 'adb').every((i) => i.status === 'ERROR')).toBe(true);
  });

  it('records each answer as a DOCTOR_ATTESTED audit row; a no is drift until a later yes', async () => {
    const t = setup();
    const first = await t.doctor.execute({ ...base, fix: false, guard: null, ask: (id) => Promise.resolve(id === 'sim-lock' ? 'no' : 'yes') });
    expect(t.audit.entries().filter((e) => e.action === 'DOCTOR_ATTESTED')).toHaveLength(8);
    expect(t.audit.entries()[0]).toMatchObject({ actor: { kind: 'system', id: 'phone:cli' }, targetKind: 'doctor-item', detail: { answer: expect.any(String) as unknown } });
    expect(first.ok && first.value.driftedChecks).toEqual(['sim-lock']);
    const second = await t.doctor.execute({ ...base, fix: false, guard: null, ask: null });
    expect(second.ok && { due: second.value.attestationsDue, drift: second.value.driftedChecks }).toEqual({ due: 0, drift: ['sim-lock'] });
    await t.clock.advance(91 * 86_400_000);
    const later = await t.doctor.execute({ ...base, fix: false, guard: null, ask: null });
    expect(later.ok && later.value.attestationsDue).toBe(8);
  });
});
```

- [ ] **Step 2: Run them and see them fail**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/application/use-cases`
Expected: FAIL, three suites, with `Cannot find module './list-devices.use-case'`, `Cannot find module './prune-retention.use-case'` and `Cannot find module './run-doctor.use-case'`.

- [ ] **Step 3: Implement**

`v2/services/phone/src/application/use-cases/list-devices.use-case.ts`:

```ts
// v2/services/phone/src/application/use-cases/list-devices.use-case.ts
import { domainError, err, ok, type Result } from '@jeeta/kernel';
import type { AppError, DeviceView, RpcResponse } from '@jeeta/contracts';
import type { DeviceMonitor } from '../device/device-monitor';
import type { DeviceRepository } from '../ports/device.repository.port';
import type { RiskGatePort } from '../ports/risk-gate.port';

export interface ListDevicesDeps { tenantId: string; monitor: DeviceMonitor; devices: DeviceRepository; riskGate: RiskGatePort }

/** v2.phone.q.devices (contracts §6.5(c)). Plan 05 owns the device part of DeviceView; the fields of later plans are
 *  reported truthfully for a phone without UI automation: no lease, no intents, uiAutomation 'down', no screen class,
 *  no evidence (plan 11 fills them from its lease, intents and UI driver). */
export class ListDevicesUseCase {
  constructor(private readonly deps: ListDevicesDeps) {}

  async execute(): Promise<Result<RpcResponse<'v2.phone.q.devices'>, AppError>> {
    const s = this.deps.monitor.snapshot();
    if (!s) return ok({ devices: [] });
    let mode: DeviceView['mode'] = 'PAUSED';
    let label = s.model ?? 'Android device';
    try {
      const row = await this.deps.devices.get(this.deps.tenantId, s.deviceId);
      if (row) {
        mode = row.mode;
        label = row.label;
      }
    } catch {
      return err(domainError('COMMON_DB_UNAVAILABLE', 'phone database unreachable', { retriable: true }));
    }
    const view: DeviceView = {
      id: s.deviceId, serial: s.serial, label, model: s.model, androidVersion: s.androidVersion,
      mode, state: s.state, stateSince: s.stateSince.toISOString(),
      metaRiskAccepted: this.deps.riskGate.accepted(),
      uiAutomation: 'down',
      screenOn: s.screenOn, screenClass: null, foregroundPackage: s.foregroundPackage,
      battery: {
        pct: s.battery?.pct ?? null, charging: s.battery ? s.battery.charging : null, plugged: s.battery ? s.battery.plugged : null,
        tempC: s.battery?.tempC ?? null, thermalStatus: s.thermalStatus,
      },
      connectivity: s.connectivity,
      lease: null,
      intents: { queued: 0, oldestQueuedAt: null, unconfirmed: 0 },
      lastEvidenceId: null,
      observedAt: s.observedAt.toISOString(),
    };
    return ok({ devices: [view] });
  }
}
```

`v2/services/phone/src/application/use-cases/prune-retention.use-case.ts`:

```ts
// v2/services/phone/src/application/use-cases/prune-retention.use-case.ts
import type { Clock } from '@jeeta/kernel';
import {
  AUDIT_LOG_RETENTION_MS, CONSUMED_EVENTS_RETENTION_MS, PROCESSED_COMMANDS_RETENTION_MS,
  type AuditLog, type ConsumedEvents, type ProcessedCommands,
} from '@jeeta/persistence';

export interface PruneRetentionDeps { tenantId: string; clock: Clock; consumed: ConsumedEvents; processed: ProcessedCommands; audit: AuditLog }
export interface PruneReport { consumedEvents: number; processedCommands: number; auditLog: number }

/** Spec §11.3 for the shared tables plan 05 uses (consumed_events 7 d, processed_commands 30 d, audit_log 3 years);
 *  the dispatched outbox rows (24 h) are pruned by OutboxRelay. Plan 11 adds intents (180 d), action_journal (30 d)
 *  and the evidence files to this use case. Stored timestamps are wall clock, so the cut-offs are too. */
export class PruneRetentionUseCase {
  constructor(private readonly deps: PruneRetentionDeps) {}

  async execute(): Promise<PruneReport> {
    const now = this.deps.clock.wallNow().getTime();
    const consumedEvents = await this.deps.consumed.prune(this.deps.tenantId, new Date(now - CONSUMED_EVENTS_RETENTION_MS));
    const processedCommands = await this.deps.processed.prune(this.deps.tenantId, new Date(now - PROCESSED_COMMANDS_RETENTION_MS));
    const auditLog = await this.deps.audit.prune(this.deps.tenantId, new Date(now - AUDIT_LOG_RETENTION_MS));
    return { consumedEvents, processedCommands, auditLog };
  }
}
```

`v2/services/phone/src/application/use-cases/run-doctor.use-case.ts`:

```ts
// v2/services/phone/src/application/use-cases/run-doctor.use-case.ts
import { domainError, err, ok, type Clock, type IdGenerator, type Result } from '@jeeta/kernel';
import { PHONE_LIMITS, type Actor, type AdbErrorCode, type AdbPort, type AppError, type LeaseGuard } from '@jeeta/contracts';
import type { AuditLog, UnitOfWork } from '@jeeta/persistence';
import { attestationStatus, type Attestation, type AttestationAnswer } from '../../domain/doctor/attestation';
import {
  ADB_DOCTOR_CHECKS, ATTESTATION_QUESTIONS, ATTESTED_CHECK_IDS, FIREWALL_UNIT, NFT_RULE_PATH,
  evaluateAdbLocalhostOnly, evaluateFirewallRule, type AdbDoctorCheck, type AttestedCheckId, type DoctorCheckId,
} from '../../domain/doctor/doctor-checks';
import { NOTIFICATION_DUMP_MARKER } from '../../domain/notifications/markers';
import type { DoctorAttestationRepository } from '../ports/doctor-attestation.repository.port';
import type { HostInspector } from '../ports/host-inspector.port';

export type DoctorStatus = 'OK' | 'DRIFT' | 'FIXED' | 'ATTESTED' | 'DUE' | 'ERROR';
export interface DoctorItemResult {
  id: DoctorCheckId;
  source: 'adb' | 'host' | 'attested';
  status: DoctorStatus;
  observed: string;
  expected: string;
  fixable: boolean;
  /** Attested items only: the newest answer is missing or older than 90 days, so the operator is asked again. */
  due: boolean;
}
export interface DoctorReport {
  deviceReachable: boolean;
  items: DoctorItemResult[];
  /** phone.device-settings metrics (contracts §6.5(f)). */
  settingsDrift: number;
  driftedChecks: string[];
  attestationsDue: number;
}
/** Asks the operator one attested item; null = skipped (stays due). */
export type AskAttestation = (id: AttestedCheckId, question: string) => Promise<AttestationAnswer | null>;
export interface RunDoctorInput {
  serial: string;
  fix: boolean;
  /** Required when fix is true: every fix mutates the device (spec §13.2 rule 8). */
  guard: LeaseGuard | null;
  ask: AskAttestation | null;
  actor: Actor;
  correlationId: string;
}
export interface RunDoctorDeps {
  tenantId: string; clock: Clock; ids: IdGenerator; adb: AdbPort; host: HostInspector;
  attestations: DoctorAttestationRepository; uow: UnitOfWork; audit: AuditLog; adbCallTimeoutMs: number;
}

const UNREACHABLE: ReadonlySet<AdbErrorCode> = new Set<AdbErrorCode>([
  'SERVER_UNREACHABLE', 'DEVICE_NOT_FOUND', 'DEVICE_OFFLINE', 'DEVICE_UNAUTHORIZED', 'NO_PERMISSIONS', 'TIMEOUT',
]);

/** `jeeta-phone doctor [--fix]` and the K2 check phone.device-settings (contracts §6.5(i), spec §12.3). */
export class RunDoctorUseCase {
  constructor(private readonly deps: RunDoctorDeps) {}

  async execute(input: RunDoctorInput): Promise<Result<DoctorReport, AppError>> {
    if (input.fix && input.guard === null) return err(domainError('PHONE_INVALID_INPUT', 'doctor --fix needs a lease guard'));
    const items: DoctorItemResult[] = [];
    let deviceReachable = true;

    for (const check of ADB_DOCTOR_CHECKS) {
      const first = await this.readAll(input.serial, check);
      if (first.kind === 'error') {
        if (UNREACHABLE.has(first.code)) deviceReachable = false;
        items.push(this.item(check, 'ERROR', first.code));
        continue;
      }
      let outcome = check.evaluate(first.outputs);
      let status: DoctorStatus = outcome.ok ? 'OK' : 'DRIFT';
      if (!outcome.ok && input.fix && input.guard && check.fixes.length > 0) {
        const fixed = await this.applyFixes(input.serial, check, input.guard);
        const again = fixed ? await this.readAll(input.serial, check) : null;
        if (again?.kind === 'outputs') {
          outcome = check.evaluate(again.outputs);
          status = outcome.ok ? 'FIXED' : 'DRIFT';
        }
      }
      items.push(this.item(check, status, outcome.observed));
    }

    const listening = await this.deps.host.listeningTcp();
    const localOnly = listening === null ? null : evaluateAdbLocalhostOnly(listening);
    items.push({
      id: 'adb-localhost-only', source: 'host', expected: '5037 bound to 127.0.0.1 / ::1 only', fixable: false, due: false,
      status: localOnly === null ? 'ERROR' : localOnly.ok ? 'OK' : 'DRIFT', observed: localOnly?.observed ?? 'ss failed',
    });
    const firewall = evaluateFirewallRule({
      unitActive: await this.deps.host.unitActive(FIREWALL_UNIT),
      ruleFile: await this.deps.host.readText(NFT_RULE_PATH),
    });
    items.push({ id: 'firewall-rule', source: 'host', expected: 'jeeta-phone.nft installed and loaded by jeeta-phone-firewall.service', fixable: false, due: false,
      status: firewall.ok ? 'OK' : 'DRIFT', observed: firewall.observed });

    items.push(...(await this.attested(input)));

    const drifted = items.filter((i) => i.status === 'DRIFT').map((i) => i.id);
    return ok({
      deviceReachable, items, settingsDrift: drifted.length, driftedChecks: drifted,
      attestationsDue: items.filter((i) => i.due).length,
    });
  }

  private item(check: AdbDoctorCheck, status: DoctorStatus, observed: string): DoctorItemResult {
    return { id: check.id, source: 'adb', status, observed, expected: check.expected, fixable: check.fixes.length > 0, due: false };
  }

  private async readAll(serial: string, check: AdbDoctorCheck):
    Promise<{ kind: 'outputs'; outputs: string[] } | { kind: 'error'; code: AdbErrorCode }> {
    const outputs: string[] = [];
    for (const args of check.reads) {
      const marker = args[0] === 'dumpsys' && args[1] === 'notification' ? NOTIFICATION_DUMP_MARKER : null;
      const r = await this.deps.adb.execOut({ serial, args, timeoutMs: this.deps.adbCallTimeoutMs, successMarker: marker }, null);
      if (r.ok) outputs.push(r.text.trim());
      else if (r.code === 'MARKER_MISSING' && marker === null) outputs.push('');   // e.g. an unset getprop prints nothing
      else return { kind: 'error', code: r.code };
    }
    return { kind: 'outputs', outputs };
  }

  private async applyFixes(serial: string, check: AdbDoctorCheck, guard: LeaseGuard): Promise<boolean> {
    for (const args of check.fixes) {
      // `settings put` / `ime …` print nothing on success, so there is no positive marker: the re-read decides.
      const r = await this.deps.adb.execOut({ serial, args, timeoutMs: this.deps.adbCallTimeoutMs, successMarker: /[\s\S]*/ }, guard);
      if (!r.ok && r.code !== 'MARKER_MISSING') return false;
    }
    return true;
  }

  private async attested(input: RunDoctorInput): Promise<DoctorItemResult[]> {
    let latest: ReadonlyMap<string, Attestation>;
    try {
      latest = await this.deps.attestations.latest(this.deps.tenantId);
    } catch {
      return ATTESTED_CHECK_IDS.map((id) => ({ id, source: 'attested' as const, status: 'ERROR' as const, observed: 'DB_UNAVAILABLE',
        expected: 'operator answer yes, at most 90 days old', fixable: false, due: false }));
    }
    const now = this.deps.clock.wallNow();
    const { due } = attestationStatus(latest, now.getTime(), PHONE_LIMITS.attestationMaxAgeMs);
    const results: DoctorItemResult[] = [];
    for (const id of ATTESTED_CHECK_IDS) {
      const expected = 'operator answer yes, at most 90 days old';
      let current = latest.get(id) ?? null;
      if (due.includes(id) && input.ask) {
        const answer = await input.ask(id, ATTESTATION_QUESTIONS[id]);
        if (answer) {
          await this.record(id, answer, input);
          current = { check: id, answer, at: this.deps.clock.wallNow() };
        }
      }
      const stillDue = current === null || now.getTime() - current.at.getTime() > PHONE_LIMITS.attestationMaxAgeMs;
      const status: DoctorStatus = current?.answer === 'no' ? 'DRIFT' : stillDue ? 'DUE' : 'ATTESTED';
      results.push({ id, source: 'attested', status, expected, fixable: false, due: stillDue,
        observed: current ? `${current.answer} ${current.at.toISOString().slice(0, 10)}` : 'never asked' });
    }
    return results;
  }

  private async record(id: AttestedCheckId, answer: AttestationAnswer, input: RunDoctorInput): Promise<void> {
    await this.deps.uow.run(async (tx) => {
      await this.deps.audit.append(tx, {
        id: this.deps.ids.next(), tenantId: this.deps.tenantId, at: this.deps.clock.wallNow(), actor: input.actor,
        action: 'DOCTOR_ATTESTED', targetKind: 'doctor-item', targetId: id, correlationId: input.correlationId,
        detail: { check: id, answer },
      });
    });
  }
}
```

- [ ] **Step 4: Run them and see them pass**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/application/use-cases`
Expected: `Tests: 9 passed, 9 total`.

- [ ] **Step 5: Commit**

```bash
git add v2/services/phone/src/application/use-cases && git commit -m "feat(v2-phone): answer q.devices, prune retention and run the doctor as use cases"
```

### Task 14: Inbound adapters — the `q.devices` responder, the three tickers and the doctor command

**Files:**
- Create: `v2/services/phone/src/adapters/inbound/bus/devices.handler.ts`
- Create: `v2/services/phone/src/adapters/inbound/schedule/device-watch.ticker.ts`, `control-poll.ticker.ts`, `retention.ticker.ts` (under `v2/services/phone/src/adapters/inbound/schedule/`)
- Create: `v2/services/phone/src/adapters/inbound/cli/doctor.command.ts`
- Test: `v2/services/phone/src/adapters/inbound/cli/doctor.command.spec.ts`

**Interfaces:**
- Consumes: `MessageBus.handle<S extends RpcSubject>(subject: S, handler: RpcHandler<S>, opts?): Promise<BusSubscription>` from `@jeeta/bus` (plan 01b, contracts §3.3; `v2.phone.q.devices` row of §5.8: callers `gateway`, actor kinds `operator`/`system`, 3000 ms); `startTicker(opts: { name; intervalMs; run(signal); scheduler; clock; logger; runImmediately? }): Ticker` and `Ticker { stop(); lastOkAt(); overruns(); lastProgressMs() }`, `Logger` from `@jeeta/platform` (plan 01b, contracts §3.5); `ListDevicesUseCase`, `PruneRetentionUseCase`, `RunDoctorUseCase`, `DoctorReport` (Task 13); `DeviceMonitor` (Task 12); `UnitRestartCounts`, `KvRiskGate` (Task 10).
- Produces: `serveDevicesQuery(bus: MessageBus, useCase: ListDevicesUseCase): Promise<BusSubscription>`; `DEVICE_WATCH_INTERVAL_MS = 1_000`, `RESTART_COUNTS_EVERY_TICKS = 10`, `startDeviceWatchTicker(deps: { monitor; restarts; scheduler; clock; logger }): Ticker`; `CONTROL_POLL_INTERVAL_MS = 5_000`, `startControlPollTicker(deps: { riskGate; scheduler; clock; logger }): Ticker`; `RETENTION_INTERVAL_MS = 3_600_000`, `startRetentionTicker(deps: { prune; scheduler; clock; logger; sinceMs?: number }): Ticker & { lastOkAgeMs(): number }` (`sinceMs`: the monotonic stamp the age counts from before the first success — a watchdog rebuild passes the old ticker's, so a rebuild never makes a failing prune look fresh); `interface DoctorCommandIo { out(line); question(prompt) }`, `formatDoctorReport(report: DoctorReport): { lines: string[]; exitCode: 0 | 1 | 2 }`, `runDoctorCommand(opts: { doctor; serial; fix; ask; guard; correlationId; io }): Promise<number>`.

The tickers are the `phone.device-watch` (1 s; restart counts every 10th run), `phone.control-poll` (5 s) and
`phone.retention` (hourly) rows of contracts §6.5(b); `phone.retention`'s `lastOkAgeMs` counts from the process start
until the first success (contracts §6.5(f)). The responder and the tickers are exercised end to end by Task 15's
component test; here they are type-checked and the doctor output is unit-tested.

- [ ] **Step 1: Write the failing test**

`v2/services/phone/src/adapters/inbound/cli/doctor.command.spec.ts`:

```ts
// v2/services/phone/src/adapters/inbound/cli/doctor.command.spec.ts
import type { DoctorReport } from '../../../application/use-cases/run-doctor.use-case';
import { formatDoctorReport } from './doctor.command';

const report = (over: Partial<DoctorReport>): DoctorReport => ({ deviceReachable: true, items: [], settingsDrift: 0, driftedChecks: [], attestationsDue: 0, ...over });

describe('jeeta-phone doctor output', () => {
  it('exit 0 clean, 1 drift, 2 unreachable or a read error', () => {
    expect(formatDoctorReport(report({})).exitCode).toBe(0);
    expect(formatDoctorReport(report({ settingsDrift: 1, items: [{ id: 'locale-en', source: 'adb', status: 'DRIFT', observed: 'tr-TR', expected: 'en', fixable: false, due: false }] })).exitCode).toBe(1);
    expect(formatDoctorReport(report({ deviceReachable: false })).exitCode).toBe(2);
    expect(formatDoctorReport(report({ items: [{ id: 'apps-installed', source: 'adb', status: 'ERROR', observed: 'TIMEOUT', expected: 'x', fixable: false, due: false }] })).exitCode).toBe(2);
  });
  it('one line per item, the fix hint only where a fix exists', () => {
    const { lines } = formatDoctorReport(report({ settingsDrift: 1, items: [{ id: 'screen-timeout-60s', source: 'adb', status: 'DRIFT', observed: '2147483647', expected: 'system screen_off_timeout = 60000', fixable: true, due: false }] }));
    expect(lines[0]).toMatch(/^DRIFT\s+screen-timeout-60s\s+2147483647 {2}expected: system screen_off_timeout = 60000 \(fixable: run with --fix\)$/);
    expect(lines.at(-1)).toBe('settingsDrift=1 attestationsDue=0 deviceReachable=true');
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/adapters/inbound`
Expected: FAIL with `Cannot find module './doctor.command' from 'src/adapters/inbound/cli/doctor.command.spec.ts'`.

- [ ] **Step 3: Implement**

`v2/services/phone/src/adapters/inbound/bus/devices.handler.ts`:

```ts
// v2/services/phone/src/adapters/inbound/bus/devices.handler.ts
import type { BusSubscription, MessageBus } from '@jeeta/bus';
import type { ListDevicesUseCase } from '../../../application/use-cases/list-devices.use-case';

/** v2.phone.q.devices (callers: gateway; contracts §5.8). Admission (actor, tenant, deadline) is the bus's (§2.3). */
export function serveDevicesQuery(bus: MessageBus, useCase: ListDevicesUseCase): Promise<BusSubscription> {
  return bus.handle('v2.phone.q.devices', () => useCase.execute());
}
```

`v2/services/phone/src/adapters/inbound/schedule/device-watch.ticker.ts`:

```ts
// v2/services/phone/src/adapters/inbound/schedule/device-watch.ticker.ts
import type { Clock, Scheduler } from '@jeeta/kernel';
import { startTicker, type Logger, type Ticker } from '@jeeta/platform';
import type { DeviceMonitor } from '../../../application/device/device-monitor';
import type { UnitRestartCounts } from '../../outbound/host/unit-restart-counts';

export const DEVICE_WATCH_INTERVAL_MS = 1_000;
export const RESTART_COUNTS_EVERY_TICKS = 10;

/** phone.device-watch (contracts §6.5(b) Tickers): 1 s, the device vitals; every 10th run the systemd restart counts. */
export function startDeviceWatchTicker(deps: { monitor: DeviceMonitor; restarts: UnitRestartCounts; scheduler: Scheduler; clock: Clock; logger: Logger }): Ticker {
  let runs = 0;
  return startTicker({
    name: 'phone.device-watch', intervalMs: DEVICE_WATCH_INTERVAL_MS, scheduler: deps.scheduler, clock: deps.clock, logger: deps.logger, runImmediately: true,
    run: async (signal) => {
      runs += 1;
      await deps.monitor.tick(signal);
      if (runs % RESTART_COUNTS_EVERY_TICKS === 1) await deps.restarts.refresh();
    },
  });
}
```

`v2/services/phone/src/adapters/inbound/schedule/control-poll.ticker.ts`:

```ts
// v2/services/phone/src/adapters/inbound/schedule/control-poll.ticker.ts
import type { Clock, Scheduler } from '@jeeta/kernel';
import { startTicker, type Logger, type Ticker } from '@jeeta/platform';
import type { KvRiskGate } from '../../outbound/bus/risk-gate.kv-adapter';

export const CONTROL_POLL_INTERVAL_MS = 5_000;

/** phone.control-poll (contracts §6.5(b)): KV v2-control/metaRiskAccepted every 5 s. Runs while the gate is closed. */
export function startControlPollTicker(deps: { riskGate: KvRiskGate; scheduler: Scheduler; clock: Clock; logger: Logger }): Ticker {
  return startTicker({
    name: 'phone.control-poll', intervalMs: CONTROL_POLL_INTERVAL_MS, scheduler: deps.scheduler, clock: deps.clock, logger: deps.logger,
    runImmediately: true, run: () => deps.riskGate.poll(),
  });
}
```

`v2/services/phone/src/adapters/inbound/schedule/retention.ticker.ts`:

```ts
// v2/services/phone/src/adapters/inbound/schedule/retention.ticker.ts
import type { Clock, Scheduler } from '@jeeta/kernel';
import { startTicker, type Logger, type Ticker } from '@jeeta/platform';
import type { PruneRetentionUseCase } from '../../../application/use-cases/prune-retention.use-case';

export const RETENTION_INTERVAL_MS = 3_600_000;

/** phone.retention (contracts §6.5(b)): hourly. `lastOkAgeMs()` feeds the phone.retention check (counted from the
 *  process start before the first success, contracts §6.5(f)). */
export function startRetentionTicker(deps: { prune: PruneRetentionUseCase; scheduler: Scheduler; clock: Clock; logger: Logger; sinceMs?: number }): Ticker & { lastOkAgeMs(): number } {
  const startedMs = deps.sinceMs ?? deps.clock.monotonicMs();
  let lastOkMs: number | null = null;
  const ticker = startTicker({
    name: 'phone.retention', intervalMs: RETENTION_INTERVAL_MS, scheduler: deps.scheduler, clock: deps.clock, logger: deps.logger, runImmediately: true,
    run: async () => {
      const report = await deps.prune.execute();
      lastOkMs = deps.clock.monotonicMs();
      deps.logger.info('retention pruned', { ...report });
    },
  });
  return Object.assign(ticker, { lastOkAgeMs: () => deps.clock.monotonicMs() - (lastOkMs ?? startedMs) });
}
```

`v2/services/phone/src/adapters/inbound/cli/doctor.command.ts`:

```ts
// v2/services/phone/src/adapters/inbound/cli/doctor.command.ts
import type { LeaseGuard } from '@jeeta/contracts';
import type { AttestationAnswer } from '../../../domain/doctor/attestation';
import type { DoctorReport, RunDoctorUseCase } from '../../../application/use-cases/run-doctor.use-case';

export interface DoctorCommandIo {
  out(line: string): void;
  /** One line of operator input; null at end of input. */
  question(prompt: string): Promise<string | null>;
}

/** Exit codes: 0 no drift, 1 drift left, 2 the device or the database could not be read. */
export function formatDoctorReport(report: DoctorReport): { lines: string[]; exitCode: 0 | 1 | 2 } {
  const lines = report.items.map((i) => {
    const tag = i.status.padEnd(8);
    const fix = i.status === 'DRIFT' && i.fixable ? ' (fixable: run with --fix)' : '';
    return `${tag} ${i.id.padEnd(30)} ${i.observed}${i.status === 'OK' || i.status === 'ATTESTED' ? '' : `  expected: ${i.expected}`}${fix}`;
  });
  lines.push(`settingsDrift=${report.settingsDrift} attestationsDue=${report.attestationsDue} deviceReachable=${String(report.deviceReachable)}`);
  const errors = report.items.some((i) => i.status === 'ERROR');
  return { lines, exitCode: !report.deviceReachable || errors ? 2 : report.settingsDrift > 0 ? 1 : 0 };
}

/** `jeeta-phone doctor [--fix] [--no-ask]` (contracts §6.5(i), spec §12.3). */
export async function runDoctorCommand(opts: {
  doctor: RunDoctorUseCase; serial: string; fix: boolean; ask: boolean; guard: LeaseGuard | null; correlationId: string; io: DoctorCommandIo;
}): Promise<number> {
  const ask = opts.ask
    ? async (_id: string, question: string): Promise<AttestationAnswer | null> => {
        for (;;) {
          const answer = (await opts.io.question(`${question} [yes/no/skip] `))?.trim().toLowerCase() ?? 'skip';
          if (answer === 'yes' || answer === 'no') return answer;
          if (answer === 'skip' || answer === '') return null;
        }
      }
    : null;
  const result = await opts.doctor.execute({
    serial: opts.serial, fix: opts.fix, guard: opts.guard, ask, correlationId: opts.correlationId,
    actor: { kind: 'system', id: 'phone:cli' },
  });
  if (!result.ok) {
    opts.io.out(`doctor failed: ${result.error.code} ${result.error.message}`);
    return 2;
  }
  const { lines, exitCode } = formatDoctorReport(result.value);
  for (const l of lines) opts.io.out(l);
  return exitCode;
}
```

- [ ] **Step 4: Run it and see it pass**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/adapters/inbound && pnpm exec tsc -b services/phone`
Expected: `Tests: 2 passed, 2 total`; `tsc -b` silent.

- [ ] **Step 5: Commit**

```bash
git add v2/services/phone/src/adapters/inbound && git commit -m "feat(v2-phone): add the q.devices responder, the device-watch, control-poll and retention tickers, and doctor output"
```

