# Phone Liveness and Device Experiments Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** The USB phone is supervised from the host: three sandboxed systemd units run as user `jeeta-phone` (adb server, Appium, the `phone` service), and the `phone` service reports every second — on its NATS heartbeat and on `127.0.0.1:4130/health/ready` — whether the adb server, Appium and the phone are alive (device state from `host:track-devices`, adb round trip, battery, thermal status, connectivity, the Meta risk gate), with `jeeta-phone doctor [--fix]`, the phone set-up runbook, and device experiments 1–6 and 9 plus the 72-hour charge-limit check of spec §12.2, whose sanitised results in `docs/v2/device-experiments.md` decide the branches of plans 11–14.

**Architecture:** `v2/services/phone` is hexagonal: pure `domain/` (dump parsers, adb host protocol, device-state derivation, doctor checks, heartbeat evaluators), `application/` (`DeviceMonitor`, three use cases, ports), adapters (the adb CLI through raw `exec-out` argv with success markers, lifted from v1 `desktop/src/adb.ts`; the adb host protocol over TCP for `host:version`, `host:devices` and `host:track-devices`; `systemctl`/`ss`; Appium `/status`; the NATS KV risk gate; Postgres through Prisma 7 raw SQL), and one composition root that wires `@jeeta/platform`'s health registry, heartbeat, watchdog and systemd notifier. Product code holds no UI automation. The experiments are a separate, never-shipped workspace package `v2/experiments/phone`.

**Tech Stack:** Node 24.21.0, pnpm 12.8.1, TypeScript 6.0.3 (strict, `module node20`), zod 4.6.5, NestJS 11.2.7 (edge only), Prisma 7.10.0 + `@prisma/adapter-pg` 7.10.0, pg 8.23.1, PostgreSQL 16.15, NATS 2.15 through `@jeeta/bus-nats` (`@nats-io/*` 3.4.0), Jest 30.5.2 + `@swc/jest` 0.2.39; Android platform-tools 37.0.1, Appium 3.8.0 + `appium-uiautomator2-driver` 8.7.0, webdriverio 9.32.0 (experiments only); systemd, polkit, udev, nftables; GitHub Actions `reactivecircus/android-emulator-runner` v2.38.0.

**Spec:** `docs/superpowers/specs/2026-10-02-jeeta-v2-architecture-design.md` (sections §5.3, §6.1, §6.4, §7.5 — "adb çağrıları", risk gate, "Kalp atışı alanları", "Cihazda doğrulanacaklar" —, §9.1, §9.3, §9.5 L0, §10.3, §10.5, §10.6, §11.3, §12.1, §12.2, §12.3, §12.8, §13.1, §13.2, §15.2, B2, Ek A) and
`docs/v2/contracts.md` (§3, §5.5, §5.8, §6.5 device part, §8.11, §9, §11)

**Depends on:** `2026-10-02-jeeta-v2-01a-foundation-workspace-libs.md`, `2026-10-02-jeeta-v2-01b-foundation-bus-persistence-infra.md`, `2026-10-02-jeeta-v2-01c-foundation-arch-testkit-ci.md`, `2026-10-02-jeeta-v2-03-monitor-service.md`; and `2026-10-02-jeeta-v2-04-gateway-console.md` for experiments 2–6 (the console's Meta risk acceptance).

**Parts:** this plan is split in two files with this same header (PLAN-RULES 18): this file is part 2 and holds Tasks 15–29; `2026-10-02-jeeta-v2-05-phone-liveness-device-experiments.md` (part 1) holds Tasks 1–14. The header sections below are repeated from part 1 unchanged.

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

### Task 15: Composition root, health checks and the component test (the plan's goal)

**Files:**
- Create: `v2/services/phone/src/composition/checks.ts`, `app.module.ts`, `wiring.ts`, `main.ts`, `cli.ts` (under `v2/services/phone/src/composition/`)
- Create: `v2/services/phone/test/support/wait-for.ts`, `v2/services/phone/test/support/phone-test-app.ts`
- Test: `v2/services/phone/test/component/phone-liveness.component.spec.ts`

**Interfaces:**
- Consumes (plan 01b unless noted; signatures of contracts §3.3–§3.5): `HealthRegistry` (`constructor(opts: { service; clock; scheduler; clockStep? })`, `define<V>(spec: CheckSpec<V>): CheckHandle<V>`, `evaluateAll(): HeartbeatCheck[]`, `stateOf(name)`, `start()`, `stop()`), `CheckHandle<V>` (`record(outcome)`, `remove()`), `Evaluation`, `SampleOutcome<V>`, `registerStandardChecks(opts: { service; registry; clockStep; bus; db?; outbox? })`, `ClockStepDetector`, `GracefulShutdown` (`register(step)`, `install()`, `shutdown(reason, code)`, `shuttingDown`), `ProcessWatchdog` (`registerLoop`, `registerDependency`, `start()`, `stop()`), `createSystemdNotifier(): SystemdNotifier | null` (`ready()`, `watchdog()`, `stopping()`), `MetricsRegistry`, `PlatformModule.forRoot(opts)`, `bootstrapService(opts): Promise<INestApplication>`, `createLogger(opts): Logger`, `loadConfig(schema)`, `readSecretFile(path)`, `readSecretFileBytes(path)`, `runWithContext` from `@jeeta/platform`; `createNatsBus(opts): NatsMessageBus` (`start()`, `firstConnect()`, `probeFreshConnection(t)`), `HeartbeatPublisher`, `OutboxRelay` from `@jeeta/bus-nats`; `PgOutboxStore`, `OutboxEventSink`, `PgConsumedEvents`, `PgProcessedCommands`, `PrismaUnitOfWork`, `PgAuditLog`, `pgPing`, `probeFreshPg`, `migrateUp(opts)`, `migrateDown(opts): Promise<DownReport>` from `@jeeta/persistence-pg`; `InMemoryBus`, `InMemoryBusNetwork` from `@jeeta/bus`; `RealScheduler`, `SystemClock`, `UuidV7Generator` from `@jeeta/kernel` (plan 01a); `HEARTBEAT_INTERVAL_MS`, `CheckId`, `makeRequest`, `DeviceStateChangedSchema`, `PhoneDevicesResponseSchema`, `HeartbeatCheck`, `LeaseGuard` from `@jeeta/contracts` (plan 01a); `createTestSchema`, `startPostgres`, `requireDocker` from `@jeeta/test-kit`; everything of Tasks 2–14.
- Produces: `interface PhoneCheckDeps`, `definePhoneChecks(deps: PhoneCheckDeps): DeviceMonitorObserver`; `createPhoneAppModule(opts): Type<unknown>`; `interface PhoneOverrides { clock?; scheduler?; ids?; logger?; bus?; prisma?; databaseUrl?; runner?; adb?; tracker?; units?; appium?; host?; exit? }`, `interface PhoneApp { config; logger; bus; registry; monitor; riskGate; shutdown; watchdog; notifier; appModule; start(): Promise<void> }`, `configurePhoneApp(config: PhoneEnv, overrides?: PhoneOverrides): PhoneApp` (contracts §9.3); entry points `dist/composition/main.js` (the `jeeta-phone` unit) and `dist/composition/cli.js` (`doctor [--fix] [--no-ask]`, `migrate up|down [--steps N]|status`); test support `waitFor(cond, what, timeoutMs?)`, `phoneTestApp(opts: { bus: MessageBus; databaseUrl: string; schema?: string }): PhoneTestApp` (`schema` = `TestSchema.schema`, bound to the Prisma client per D82).

Supervision is part of "done" (PLAN-RULES 7). This task wires, in the order of contracts §3.5:

- **Heartbeat** every `HEARTBEAT_INTERVAL_MS` on `v2.sys.hb.phone` (`HeartbeatPublisher`), carrying the checks of
  this plan: `phone.db`, `phone.outbox`, `phone.clock-step` (standard), `phone.control` (memory source: the gate),
  `phone.adb-server` (sampler: `host:version`, 800 ms, 3 failures → down), `phone.appium-server` (sampler:
  `/status`), `phone.retention` (memory: ticker age), and per device `phone.device:<dev>` (memory: the monitor's
  snapshot), `phone.battery:<dev>` and `phone.charging:<dev>` (push: the monitor's vitals),
  `phone.device-settings:<dev>` (K2 sampler, 900 s, 120 s timeout: the doctor's adb and host checks).
- **Health endpoint** `127.0.0.1:4130` (`/health/live`, `/health/ready`, `/metrics` from `PlatformModule`); readiness
  checks `phone.db` and `phone.adb-server` (contracts §6.5(g)).
- **Failure per outbound port:** Postgres → `phone.db` down (and the monitor keeps supervising from memory);
  NATS → the bus status (standard) and the watchdog's fresh-connection probe; adb server → `phone.adb-server`;
  the phone → `phone.device:<dev>`; Appium → `phone.appium-server`; systemd → `systemdRestarts.*` metrics `null`;
  the KV → `phone.control` `unknown` / growing `controlReadAgeMs`.
- **Watchdog** loops `outbox-relay`, `heartbeat`, `phone.device-watch`, `phone.control-poll` and `phone.retention`
  (each rebuilt when it stalls; contracts §3.5: "tickers register with hasPendingWork = () => true") and the
  dependencies `postgres` and `nats`; `WATCHDOG=1` through the systemd notifier; `READY=1` once the endpoints listen.
  `bootstrapService` (contracts §3.5: "installs shutdown + watchdog") is the ONE place that calls
  `shutdown.install()` and `watchdog.start()`: `GracefulShutdown.install()` adds a SIGTERM listener per call, and two
  listeners turn one SIGTERM into "second shutdown request: exiting now" (exit 1, no drain). `start()` therefore
  installs no signal handler; the component tests call `shutdown.shutdown()` themselves.
- **Shutdown** within `SHUTDOWN_BUDGET_MS.phone` (60 s): stop intake (`STOPPING=1`), drain tickers, tracker, relay,
  registry; close heartbeat, watchdog, bus, Prisma.

The CLI holds no in-memory lease: `doctor --fix` writes only while the device is `PAUSED`, under a process-local
guard aborted by SIGINT (Contract addition C14).

- [ ] **Step 1: Write the failing test**

`v2/services/phone/test/support/wait-for.ts`:

```ts
// v2/services/phone/test/support/wait-for.ts
/** Polls `cond` every 50 ms on real time until it holds, or fails the test with `what`. */
export async function waitFor(cond: () => boolean | Promise<boolean>, what: string, timeoutMs = 10_000): Promise<void> {
  const end = Date.now() + timeoutMs;
  while (!(await cond())) {
    if (Date.now() > end) throw new Error(`timed out waiting for: ${what}`);
    await new Promise((r) => setTimeout(r, 50));
  }
}
```

`v2/services/phone/test/support/phone-test-app.ts`:

```ts
// v2/services/phone/test/support/phone-test-app.ts
import type { MessageBus } from '@jeeta/bus';
import { createLogger } from '@jeeta/platform';
import { PhoneEnvSchema, type PhoneEnv } from '../../src/composition/config';
import { configurePhoneApp, type PhoneApp } from '../../src/composition/wiring';
import { createPrismaClient } from '../../src/adapters/outbound/persistence/prisma-client';
import { DUMPS, FakeAdb } from '../fakes/fake-adb.fake';
import { FakeAppium, FakeDeviceTracker, FakeHostInspector, FakeHostUnits } from '../fakes/fake-host.fake';

/** A phone app on a real test schema with the device world faked (component and NATS contract tests). */
export interface PhoneTestApp { app: PhoneApp; adb: FakeAdb; tracker: FakeDeviceTracker; appium: FakeAppium; exits: number[]; config: PhoneEnv }

/** `schema` is the suite's TestSchema.schema: the Prisma client is bound to it (contracts §9.2, D82). */
export function phoneTestApp(opts: { bus: MessageBus; databaseUrl: string; schema?: string }): PhoneTestApp {
  const config = PhoneEnvSchema.parse({
    NODE_ENV: 'test', LOG_LEVEL: 'warn', NATS_URL: 'nats://127.0.0.1:4222', NATS_NKEY_SEED_FILE: '/nonexistent',
    DATABASE_URL_FILE: '/nonexistent', PHONE_SECRET_KEYS_FILE: '/nonexistent', SERVICE_INSTANCE: 'phone:test',
  });
  const adb = new FakeAdb((args) => {
    const cmd = args.join(' ');
    if (cmd === 'getprop sys.boot_completed') return '1';
    if (cmd.startsWith('getprop ro.')) return 'Test';
    if (cmd === 'dumpsys battery') return DUMPS.battery({ level: 81, status: 2, usb: true });
    if (cmd === 'dumpsys deviceidle') return DUMPS.deviceidle(false);
    if (cmd === 'dumpsys thermalservice') return DUMPS.thermal(0);
    if (cmd === 'dumpsys window displays') return DUMPS.window(null);
    if (cmd === 'dumpsys connectivity') return DUMPS.connectivity(100);
    return '0';
  });
  const tracker = new FakeDeviceTracker();
  const appium = new FakeAppium();
  const exits: number[] = [];
  const app = configurePhoneApp(config, {
    bus: opts.bus, prisma: createPrismaClient(opts.databaseUrl, { max: 2, schema: opts.schema }), databaseUrl: opts.databaseUrl, adb, tracker, appium,
    units: new FakeHostUnits(), host: new FakeHostInspector(),
    logger: createLogger({ service: 'phone', version: 'test', level: 'warn' }),
    exit: ((code: number) => { exits.push(code); return undefined as never; }),
  });
  return { app, adb, tracker, appium, exits, config };
}
```

`v2/services/phone/test/component/phone-liveness.component.spec.ts`:

```ts
// v2/services/phone/test/component/phone-liveness.component.spec.ts
// The plan's goal in one test: the phone's liveness is on the 1 s heartbeat, a pulled USB cable is red at once and
// written as phone.device-state-changed, the adb server's loss is red after 3 s, the risk gate is read from the KV,
// and v2.phone.q.devices answers — real Postgres, in-memory bus, faked device world.
import { join } from 'node:path';
import { RealScheduler, SystemClock, UuidV7Generator } from '@jeeta/kernel';
import { DeviceStateChangedSchema, makeRequest, PhoneDevicesResponseSchema, type HeartbeatCheck } from '@jeeta/contracts';
import { InMemoryBus, InMemoryBusNetwork } from '@jeeta/bus';
import { createTestSchema, requireDocker, startPostgres, type PgContainer, type TestSchema } from '@jeeta/test-kit';
import { phoneTestApp, type PhoneTestApp } from '../support/phone-test-app';
import { waitFor } from '../support/wait-for';

const TENANT = '01900000-0000-7000-8000-000000000001';
const RISK = JSON.stringify({
  acceptanceId: '01900000-0000-7000-8000-000000000101', operatorId: '01900000-0000-7000-8000-000000000102',
  item: 'META_TERMS_PHONE_CHANNELS', statementVersion: '2026-10-02', acceptedAt: '2026-10-02T10:00:00.000Z',
});

let pg: PgContainer;
let schema: TestSchema;
let t: PhoneTestApp;
let sigtermBefore = 0;
const clock = new SystemClock();
const scheduler = new RealScheduler();
const network = new InMemoryBusNetwork();
const phoneBus = new InMemoryBus({ service: 'phone', tenantId: TENANT, clock, scheduler, network });
const gatewayBus = new InMemoryBus({ service: 'gateway', tenantId: TENANT, clock, scheduler, network });
// only auth writes v2-control/metaRiskAccepted (contracts §5.5); the in-memory bus enforces the KV writers
const authBus = new InMemoryBus({ service: 'auth', tenantId: TENANT, clock, scheduler, network });

const checks = (): HeartbeatCheck[] => t.app.registry.evaluateAll();
const check = (prefix: string): HeartbeatCheck | undefined => checks().find((c) => c.name === prefix || c.name.startsWith(`${prefix}:`));

beforeAll(async () => {
  await requireDocker();
  pg = await startPostgres();
  schema = await createTestSchema(pg, { service: 'phone', serviceDir: join(__dirname, '..', '..') });
  t = phoneTestApp({ bus: phoneBus, databaseUrl: schema.runtimeUrl, schema: schema.schema });
  sigtermBefore = process.listenerCount('SIGTERM');
  await t.app.start();
}, 120_000);
afterAll(async () => {
  if (t && !t.app.shutdown.shuttingDown) await t.app.shutdown.shutdown('test end', 0);
  await schema?.drop();
  await pg?.stop();
});

describe('phone liveness (plan 05 goal)', () => {
  it('start() installs no signal handler: bootstrapService does, exactly once (contracts §3.5)', () => {
    // two SIGTERM listeners would turn one systemd stop into "second shutdown request" = exit 1 without a drain
    expect(process.listenerCount('SIGTERM')).toBe(sigtermBefore);
  });

  it('reports every plan-05 check on the heartbeat once the phone is attached', async () => {
    t.tracker.connect([{ serial: 'SER-A', state: 'device', model: null }]);
    await waitFor(() => check('phone.device')?.metrics['device.state'] === 'ready', 'device ready');
    const names = checks().map((c) => c.name.replace(/:.*$/, ''));
    expect(names).toEqual(expect.arrayContaining([
      'phone.db', 'phone.bus', 'phone.outbox', 'phone.clock-step', 'phone.control', 'phone.adb-server', 'phone.appium-server',
      'phone.retention', 'phone.device', 'phone.battery', 'phone.charging', 'phone.device-settings',
    ]));
    await waitFor(() => check('phone.battery')?.metrics['battery.pct'] === 81, 'battery sampled');
    expect(check('phone.device')?.state).toBe('up');
    expect(check('phone.adb-server')).toMatchObject({ state: 'up', metrics: { adbServer: 'up', 'systemdRestarts.adb': 0 } });
    expect(check('phone.control')).toMatchObject({ state: 'up', detail: 'NOT_ACCEPTED' });
  });

  it('a pulled USB cable is red on the very next evaluation and is written as device-state-changed', async () => {
    t.tracker.push([]);
    expect(check('phone.device')).toMatchObject({ state: 'down', detail: 'NOT_LISTED', metrics: { 'device.state': 'absent' } });
    await waitFor(() => phoneBus.published().some((e) => e.type === 'phone.device-state-changed' && DeviceStateChangedSchema.parse(e.data).to === 'absent'), 'absent event relayed');
    t.tracker.push([{ serial: 'SER-A', state: 'device', model: null }]);
    await waitFor(() => check('phone.device')?.metrics['device.state'] === 'ready', 'ready again');
  });

  it('answers v2.phone.q.devices with the device view', async () => {
    const r = await gatewayBus.request('v2.phone.q.devices', makeRequest('v2.phone.q.devices', {}, {
      id: new UuidV7Generator().next(), occurredAt: clock.wallNowIso(), tenantId: TENANT, correlationId: new UuidV7Generator().next(),
      causationId: null, actor: { kind: 'system', id: 'gateway:component-test' }, idempotencyKey: null, deadlineAt: new Date(Date.now() + 3_000).toISOString(),
    }));
    expect(r.ok).toBe(true);
    const view = PhoneDevicesResponseSchema.parse(r.ok ? r.value : null).devices[0];
    expect(view).toMatchObject({ serial: 'SER-A', state: 'ready', mode: 'PAUSED', uiAutomation: 'down', metaRiskAccepted: false });
  });

  it('the risk acceptance in v2-control opens the gate within one poll', async () => {
    await authBus.kvPut('v2-control', 'metaRiskAccepted', RISK);
    await waitFor(() => check('phone.control')?.detail === 'ACCEPTED', 'gate read', 8_000);
  });

  it('a dead adb server is red after three failed seconds; the device check goes unknown with the tracker', async () => {
    t.adb.serverUp = false;
    t.tracker.disconnect();
    expect(check('phone.device')?.state).toBe('unknown');
    await waitFor(() => check('phone.adb-server')?.state === 'down', 'adb-server down', 8_000);
    t.adb.serverUp = true;
    t.tracker.connect([{ serial: 'SER-A', state: 'device', model: null }]);
    await waitFor(() => check('phone.adb-server')?.state === 'up' && check('phone.device')?.state === 'up', 'recovered', 8_000);
  });

  it('shuts down within the phone budget and exits 0', async () => {
    await t.app.shutdown.shutdown('test', 0);
    expect(t.exits).toEqual([0]);
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.contract.config.cjs test/component`
Expected: FAIL with `Cannot find module '../../src/composition/wiring' from 'test/support/phone-test-app.ts'`.

- [ ] **Step 3: Implement**

`v2/services/phone/src/composition/checks.ts`:

```ts
// v2/services/phone/src/composition/checks.ts
import type { Clock } from '@jeeta/kernel';
import type { AdbPort, CheckId } from '@jeeta/contracts';
import type { CheckHandle, Evaluation, HealthRegistry, SampleOutcome } from '@jeeta/platform';
import {
  evaluateAdbServer, evaluateAppiumServer, evaluateBattery, evaluateCharging, evaluateControl, evaluateDevice,
  evaluateDeviceSettings, evaluateRetention, type CheckVerdict, type ServerSample, type SettingsCheckInput,
} from '../domain/health/phone-evaluators';
import type { DeviceMonitor, DeviceMonitorObserver, VitalsSample } from '../application/device/device-monitor';
import type { AppiumServerProbe } from '../application/ports/appium-server.port';
import type { RiskGatePort } from '../application/ports/risk-gate.port';
import type { RunDoctorUseCase } from '../application/use-cases/run-doctor.use-case';
import type { UnitRestartCounts } from '../adapters/outbound/host/unit-restart-counts';

/** Catalog cadences (contracts §8.11; HealthRegistry.define refuses another value). */
const K1_MS = 1_000;
const SETTINGS_MS = 900_000;
const SERVER_TIMEOUT_MS = 800;

const asEvaluation = (v: CheckVerdict, ref: Evaluation['ref'] = null): Evaluation => ({ state: v.state, detail: v.detail, metrics: v.metrics, ref });
const unknown = <V>(o: SampleOutcome<V>): Evaluation => ({ state: 'unknown', detail: o.ok ? null : o.error, metrics: {}, ref: null });

export interface PhoneCheckDeps {
  registry: HealthRegistry;
  clock: Clock;
  adb: AdbPort;
  appium: AppiumServerProbe;
  restarts: UnitRestartCounts;
  riskGate: RiskGatePort;
  retentionAgeMs: () => number;
  monitor: () => DeviceMonitor;
  doctor: RunDoctorUseCase;
  correlationId: () => string;
}

/** The checks of contracts §6.5(f) that plan 05 reports (the rest belong to plans 11–14). Returns the observer the
 *  DeviceMonitor drives: device-subject checks are (re)defined when the active device id is known. */
export function definePhoneChecks(deps: PhoneCheckDeps): DeviceMonitorObserver {
  const { registry } = deps;
  registry.define<{ accepted: boolean | null; readAgeMs: number | null }>({
    name: 'phone.control', tier: 'K1', readiness: false, cadenceMs: K1_MS,
    source: { kind: 'memory', read: () => ({ accepted: deps.riskGate.accepted(), readAgeMs: deps.riskGate.lastReadAgeMs() }) },
    evaluate: (o) => (o.ok ? asEvaluation(evaluateControl(o.value)) : unknown(o)),
  });
  let adbFailures = 0;
  registry.define<ServerSample>({
    name: 'phone.adb-server', tier: 'K1', readiness: true, cadenceMs: K1_MS,
    source: { kind: 'sampler', timeoutMs: 900, sample: async () => {
      const r = await deps.adb.serverVersion(SERVER_TIMEOUT_MS);
      adbFailures = r.ok ? 0 : adbFailures + 1;
      return { up: r.ok, latencyMs: r.ok ? r.durationMs : null, consecutiveFailures: adbFailures, restarts: deps.restarts.adb() };
    } },
    evaluate: (o) => (o.ok ? asEvaluation(evaluateAdbServer(o.value)) : unknown(o)),
  });
  let appiumFailures = 0;
  registry.define<ServerSample>({
    name: 'phone.appium-server', tier: 'K1', readiness: false, cadenceMs: K1_MS,
    source: { kind: 'sampler', timeoutMs: 900, sample: async () => {
      const r = await deps.appium.status(SERVER_TIMEOUT_MS);
      appiumFailures = r.up ? 0 : appiumFailures + 1;
      return { up: r.up, latencyMs: r.latencyMs, consecutiveFailures: appiumFailures, restarts: deps.restarts.appium() };
    } },
    evaluate: (o) => (o.ok ? asEvaluation(evaluateAppiumServer(o.value)) : unknown(o)),
  });
  registry.define<number>({
    name: 'phone.retention', tier: 'K1', readiness: false, cadenceMs: K1_MS,
    source: { kind: 'memory', read: deps.retentionAgeMs },
    evaluate: (o) => (o.ok ? asEvaluation(evaluateRetention(o.value)) : unknown(o)),
  });

  let handles: Array<CheckHandle<unknown>> = [];
  let battery: CheckHandle<VitalsSample> | null = null;
  let charging: CheckHandle<VitalsSample> | null = null;
  let activeId: string | null = null;

  return {
    onActiveDevice(deviceId: string, serial: string): void {
      if (activeId === deviceId) return;
      for (const h of handles) h.remove();
      activeId = deviceId;
      const id = (check: string): CheckId => `${check}:${deviceId}`;
      const ref = { service: 'phone' as const, kind: 'device' as const, id: deviceId };
      const device = registry.define<ReturnType<DeviceMonitor['snapshot']>>({
        name: id('phone.device'), tier: 'K1', readiness: false, cadenceMs: K1_MS,
        source: { kind: 'memory', read: () => deps.monitor().snapshot() },
        evaluate: (o) => {
          const s = o.ok ? o.value : null;
          if (!s) return { state: 'unknown', detail: 'NO_DEVICE', metrics: {}, ref };
          return asEvaluation(evaluateDevice({
            trackerConnected: s.trackerConnected, state: s.state, reason: s.stateReason, adbRoundTripMs: s.adbRoundTripMs,
            screenOn: s.screenOn, connectivity: s.connectivity, foregroundPackage: s.foregroundPackage,
          }), ref);
        },
      });
      battery = registry.define<VitalsSample>({
        name: id('phone.battery'), tier: 'K1', readiness: false, cadenceMs: K1_MS, source: { kind: 'push' },
        evaluate: (o) => (o.ok ? asEvaluation(evaluateBattery({ ...o.value.battery, thermalStatus: o.value.thermalStatus }), ref) : unknown(o)),
      });
      charging = registry.define<VitalsSample>({
        name: id('phone.charging'), tier: 'K1', readiness: false, cadenceMs: K1_MS, source: { kind: 'push' },
        evaluate: (o) => (o.ok ? asEvaluation(evaluateCharging({ plugged: o.value.battery.plugged, notChargingForMs: o.value.notChargingForMs }), ref) : unknown(o)),
      });
      const settings = registry.define<SettingsCheckInput>({
        name: id('phone.device-settings'), tier: 'K2', readiness: false, cadenceMs: SETTINGS_MS,
        source: { kind: 'sampler', timeoutMs: 120_000, sample: async () => {
          const r = await deps.doctor.execute({ serial, fix: false, guard: null, ask: null, actor: { kind: 'system', id: 'phone:settings-check' }, correlationId: deps.correlationId() });
          if (!r.ok) throw new Error(r.error.code);
          return { deviceReachable: r.value.deviceReachable, settingsDrift: r.value.settingsDrift, driftedChecks: r.value.driftedChecks, attestationsDue: r.value.attestationsDue };
        } },
        evaluate: (o) => (o.ok ? asEvaluation(evaluateDeviceSettings(o.value), ref) : unknown(o)),
      });
      handles = [device, battery, charging, settings] as Array<CheckHandle<unknown>>;
    },
    onVitals(sample: VitalsSample): void {
      if (sample.deviceId !== activeId) return;
      battery?.record({ ok: true, value: sample });
      charging?.record({ ok: true, value: sample });
    },
  };
}
```

`v2/services/phone/src/composition/app.module.ts`:

```ts
// v2/services/phone/src/composition/app.module.ts
import { Module, type Type } from '@nestjs/common';
import { PlatformModule } from '@jeeta/platform';

/** The phone serves only /health/live, /health/ready and /metrics (spec §6.3), all from PlatformModule. The module
 *  class is created at run time because PlatformModule.forRoot needs the live registry, metrics and watchdog. */
export function createPhoneAppModule(opts: Parameters<typeof PlatformModule.forRoot>[0]): Type<unknown> {
  @Module({ imports: [PlatformModule.forRoot(opts)] })
  class PhoneAppModule {}
  return PhoneAppModule;
}
```

`v2/services/phone/src/composition/wiring.ts`:

```ts
// v2/services/phone/src/composition/wiring.ts
import { hostname } from 'node:os';
import type { Type } from '@nestjs/common';
import { RealScheduler, SystemClock, UuidV7Generator, type Clock, type IdGenerator, type Scheduler } from '@jeeta/kernel';
import { HEARTBEAT_INTERVAL_MS, type AdbPort } from '@jeeta/contracts';
import type { MessageBus } from '@jeeta/bus';
import { createNatsBus, HeartbeatPublisher, OutboxRelay, type NatsMessageBus } from '@jeeta/bus-nats';
import {
  OutboxEventSink, PgAuditLog, PgConsumedEvents, PgOutboxStore, PgProcessedCommands, PrismaUnitOfWork, pgPing, probeFreshPg,
} from '@jeeta/persistence-pg';
import {
  ClockStepDetector, createLogger, createSystemdNotifier, GracefulShutdown, HealthRegistry, MetricsRegistry, ProcessWatchdog,
  readSecretFile, readSecretFileBytes, registerStandardChecks, runWithContext, type Logger, type SystemdNotifier,
} from '@jeeta/platform';
import { DeviceMonitor } from '../application/device/device-monitor';
import type { AppiumServerProbe } from '../application/ports/appium-server.port';
import type { DeviceTrackerPort } from '../application/ports/device-tracker.port';
import type { HostInspector } from '../application/ports/host-inspector.port';
import type { HostUnits } from '../application/ports/host-units.port';
import { ListDevicesUseCase } from '../application/use-cases/list-devices.use-case';
import { PruneRetentionUseCase } from '../application/use-cases/prune-retention.use-case';
import { RunDoctorUseCase } from '../application/use-cases/run-doctor.use-case';
import { serveDevicesQuery } from '../adapters/inbound/bus/devices.handler';
import { CONTROL_POLL_INTERVAL_MS, startControlPollTicker } from '../adapters/inbound/schedule/control-poll.ticker';
import { DEVICE_WATCH_INTERVAL_MS, startDeviceWatchTicker } from '../adapters/inbound/schedule/device-watch.ticker';
import { RETENTION_INTERVAL_MS, startRetentionTicker } from '../adapters/inbound/schedule/retention.ticker';
import { AdbCliAdapter } from '../adapters/outbound/adb/adb-cli.adapter';
import { AdbSocketDeviceTracker } from '../adapters/outbound/adb/adb-device-tracker.adapter';
import { adbServerPort } from '../adapters/outbound/adb/adb-socket';
import { NodeProcessRunner, type ProcessRunner } from '../adapters/outbound/adb/process-runner';
import { KvRiskGate } from '../adapters/outbound/bus/risk-gate.kv-adapter';
import { HostInspectorAdapter } from '../adapters/outbound/host/host-inspector.adapter';
import { SystemdUnits } from '../adapters/outbound/host/systemd-units.adapter';
import { UnitRestartCounts } from '../adapters/outbound/host/unit-restart-counts';
import { AppiumStatusProbe } from '../adapters/outbound/http/appium-status.adapter';
import { PgDeviceRepository } from '../adapters/outbound/persistence/device.repository.pg';
import { PgDoctorAttestationRepository } from '../adapters/outbound/persistence/doctor-attestation.repository.pg';
import { createPrismaClient, type PrismaClient } from '../adapters/outbound/persistence/prisma-client';
import { createPhoneAppModule } from './app.module';
import { definePhoneChecks } from './checks';
import type { PhoneEnv } from './config';

/** What tests replace (contracts §9.3: configure<Svc>App(config, overrides?) is used by main and by tests). */
export interface PhoneOverrides {
  clock?: Clock;
  scheduler?: Scheduler;
  ids?: IdGenerator;
  logger?: Logger;
  bus?: MessageBus;
  prisma?: PrismaClient;
  databaseUrl?: string;
  runner?: ProcessRunner;
  adb?: AdbPort;
  tracker?: DeviceTrackerPort;
  units?: HostUnits;
  appium?: AppiumServerProbe;
  host?: HostInspector;
  exit?: (code: number) => never;
}

export interface PhoneApp {
  config: PhoneEnv;
  logger: Logger;
  bus: MessageBus;
  registry: HealthRegistry;
  monitor: DeviceMonitor;
  riskGate: KvRiskGate;
  shutdown: GracefulShutdown;
  watchdog: ProcessWatchdog;
  notifier: SystemdNotifier | null;
  appModule: Type<unknown>;
  /** Handlers, tickers, relay, tracker, heartbeat; registers the watchdog's loops and the shutdown steps. Never waits
   *  for NATS or Postgres (spec §6.4, §12.1). Installs no signal handler and does not start the watchdog: main.ts's
   *  bootstrapService does both, exactly once (contracts §3.5). */
  start(): Promise<void>;
}

const SERVICE = 'phone' as const;

/** Composition root of the phone service (the only place that binds ports to adapters; contracts §3.5 order). */
export function configurePhoneApp(config: PhoneEnv, overrides: PhoneOverrides = {}): PhoneApp {
  const startedAt = new Date();
  const logger = overrides.logger ?? createLogger({ service: SERVICE, version: config.APP_VERSION, level: config.LOG_LEVEL });
  const clock = overrides.clock ?? new SystemClock();
  const scheduler = overrides.scheduler ?? new RealScheduler();
  const ids = overrides.ids ?? new UuidV7Generator(clock);
  const instance = config.SERVICE_INSTANCE ?? `${hostname()}:${process.pid}`;
  const shutdown = new GracefulShutdown({ service: SERVICE, logger, ...(overrides.exit ? { exit: overrides.exit } : {}) });
  const clockStep = new ClockStepDetector({ clock, scheduler });
  const registry = new HealthRegistry({ service: SERVICE, clock, scheduler, clockStep });

  const databaseUrl = overrides.databaseUrl ?? readSecretFile(config.DATABASE_URL_FILE);
  const prisma = overrides.prisma ?? createPrismaClient(databaseUrl, { max: config.DB_POOL_MAX });
  const natsBus: NatsMessageBus | null = overrides.bus ? null : createNatsBus({
    service: SERVICE, instance, servers: config.NATS_URL, nkeySeed: readSecretFileBytes(config.NATS_NKEY_SEED_FILE),
    tenantId: config.TENANT_ID, clock, ids, scheduler, logger, runInContext: (ctx, fn) => runWithContext(ctx, fn),
  });
  const bus: MessageBus = overrides.bus ?? (natsBus as NatsMessageBus);
  natsBus?.start();

  const outboxStore = new PgOutboxStore(prisma);
  const relay = new OutboxRelay({ store: outboxStore, bus, clock, scheduler, logger });
  const events = new OutboxEventSink(outboxStore, { onAppended: () => relay.wake() });
  const consumed = new PgConsumedEvents(prisma);
  const processed = new PgProcessedCommands(prisma);
  const uow = new PrismaUnitOfWork(prisma, { consumed, processed, clock });
  const audit = new PgAuditLog(prisma);
  registerStandardChecks({
    service: SERVICE, registry, clockStep, bus,
    db: { ping: (t) => pgPing(prisma, t) },
    outbox: { stats: () => outboxStore.stats(clock.wallNow()) },
  });

  const runner = overrides.runner ?? new NodeProcessRunner();
  const adb = overrides.adb ?? new AdbCliAdapter({ adbBin: config.PHONE_ADB_BIN, serverSocket: config.PHONE_ADB_SERVER_SOCKET, runner });
  const tracker = overrides.tracker ?? new AdbSocketDeviceTracker({ port: adbServerPort(config.PHONE_ADB_SERVER_SOCKET), scheduler });
  const units = overrides.units ?? new SystemdUnits({ systemctlBin: config.PHONE_SYSTEMCTL_BIN, runner });
  const appium = overrides.appium ?? new AppiumStatusProbe(config.PHONE_APPIUM_URL);
  const host = overrides.host ?? new HostInspectorAdapter({ runner, systemctlBin: config.PHONE_SYSTEMCTL_BIN });
  const restarts = new UnitRestartCounts(units);
  const riskGate = new KvRiskGate(bus, clock);
  const devices = new PgDeviceRepository(prisma);
  const doctor = new RunDoctorUseCase({
    tenantId: config.TENANT_ID, clock, ids, adb, host, attestations: new PgDoctorAttestationRepository(prisma), uow, audit,
    adbCallTimeoutMs: config.PHONE_ADB_CALL_TIMEOUT_MS,
  });
  const prune = new PruneRetentionUseCase({ tenantId: config.TENANT_ID, clock, consumed, processed, audit });

  let retentionAgeMs: () => number = () => 0;
  let monitorRef: DeviceMonitor | null = null;
  const observer = definePhoneChecks({
    registry, clock, adb, appium, restarts, riskGate, doctor,
    retentionAgeMs: () => retentionAgeMs(),
    monitor: () => monitorRef as DeviceMonitor,
    correlationId: () => ids.next(),
  });
  const monitor = new DeviceMonitor({
    tenantId: config.TENANT_ID, configuredSerial: config.PHONE_DEVICE_SERIAL ?? null, clock, ids, adb, devices, uow, events, log: logger, observer,
  });
  monitorRef = monitor;

  const metrics = new MetricsRegistry(SERVICE);
  const notifier = createSystemdNotifier();
  const watchdog = new ProcessWatchdog({ logger, clock, scheduler, shutdown, onBeat: () => notifier?.watchdog() });
  const heartbeat = new HeartbeatPublisher({
    bus, checks: () => registry.evaluateAll(), service: SERVICE, instance, version: config.APP_VERSION, startedAt, clock, scheduler,
  });
  const appModule = createPhoneAppModule({ service: SERVICE, version: config.APP_VERSION, startedAt, registry, metrics, watchdog });

  return {
    config, logger, bus, registry, monitor, riskGate, shutdown, watchdog, notifier, appModule,
    async start(): Promise<void> {
      await serveDevicesQuery(bus, new ListDevicesUseCase({ tenantId: config.TENANT_ID, monitor, devices, riskGate }));
      clockStep.start();
      registry.start();
      relay.start();
      tracker.start(monitor);
      let deviceWatch = startDeviceWatchTicker({ monitor, restarts, scheduler, clock, logger });
      let control = startControlPollTicker({ riskGate, scheduler, clock, logger });
      let retention = startRetentionTicker({ prune, scheduler, clock, logger });
      retentionAgeMs = () => retention.lastOkAgeMs();
      watchdog.registerLoop({ name: 'outbox-relay', cadenceMs: 250, lastProgressMs: () => relay.lastProgressMs(), hasPendingWork: () => relay.hasPendingWork(), rebuild: () => relay.restart() });
      watchdog.registerLoop({ name: 'heartbeat', cadenceMs: HEARTBEAT_INTERVAL_MS, lastProgressMs: () => heartbeat.lastProgressMs(), hasPendingWork: () => true, rebuild: () => heartbeat.restart() });
      watchdog.registerLoop({
        name: 'phone.device-watch', cadenceMs: DEVICE_WATCH_INTERVAL_MS, lastProgressMs: () => deviceWatch.lastProgressMs(), hasPendingWork: () => true,
        rebuild: async () => { await deviceWatch.stop(); deviceWatch = startDeviceWatchTicker({ monitor, restarts, scheduler, clock, logger }); },
      });
      watchdog.registerLoop({
        name: 'phone.control-poll', cadenceMs: CONTROL_POLL_INTERVAL_MS, lastProgressMs: () => control.lastProgressMs(), hasPendingWork: () => true,
        rebuild: async () => { await control.stop(); control = startControlPollTicker({ riskGate, scheduler, clock, logger }); },
      });
      watchdog.registerLoop({
        name: 'phone.retention', cadenceMs: RETENTION_INTERVAL_MS, lastProgressMs: () => retention.lastProgressMs(), hasPendingWork: () => true,
        rebuild: async () => {
          const sinceMs = clock.monotonicMs() - retention.lastOkAgeMs();   // the age keeps counting across the rebuild
          await retention.stop();
          retention = startRetentionTicker({ prune, scheduler, clock, logger, sinceMs });
        },
      });
      watchdog.registerDependency({ name: 'postgres', connected: () => registry.stateOf('phone.db') === 'up', probeFresh: (t) => probeFreshPg(databaseUrl, t) });
      if (natsBus) watchdog.registerDependency({ name: 'nats', connected: () => bus.status().connected, probeFresh: (t) => natsBus.probeFreshConnection(t) });
      heartbeat.start();
      shutdown.register({ name: 'systemd-stopping', phase: 'stop-intake', run: () => Promise.resolve(notifier?.stopping()) });
      shutdown.register({ name: 'tickers', phase: 'drain', run: async () => { await Promise.all([deviceWatch.stop(), control.stop(), retention.stop()]); } });
      shutdown.register({ name: 'device-tracker', phase: 'drain', run: () => tracker.stop() });
      shutdown.register({ name: 'outbox-relay', phase: 'drain', run: () => relay.stop() });
      shutdown.register({ name: 'health', phase: 'drain', run: async () => { clockStep.stop(); await registry.stop(); } });
      shutdown.register({ name: 'heartbeat', phase: 'close', run: () => Promise.resolve(heartbeat.stop()) });
      shutdown.register({ name: 'watchdog', phase: 'close', run: () => Promise.resolve(watchdog.stop()) });
      shutdown.register({ name: 'bus', phase: 'close', run: () => bus.close() });
      shutdown.register({ name: 'prisma', phase: 'close', run: () => prisma.$disconnect() });
    },
  };
}
```

`v2/services/phone/src/composition/main.ts`:

```ts
// v2/services/phone/src/composition/main.ts
import 'reflect-metadata';
import { bootstrapService, loadConfig } from '@jeeta/platform';
import { PhoneEnvSchema } from './config';
import { configurePhoneApp } from './wiring';

/** systemd unit jeeta-phone (Type=notify, WatchdogSec=30; contracts §6.5(i)). Starts without Docker, NATS or
 *  Postgres and waits for them (spec §12.1, §6.4); READY=1 once the health endpoints listen on 127.0.0.1:4130.
 *  bootstrapService installs the SIGTERM/SIGINT handler and starts the watchdog (contracts §3.5) — nowhere else. */
async function main(): Promise<void> {
  const config = loadConfig(PhoneEnvSchema);
  const app = configurePhoneApp(config);
  await app.start();
  await bootstrapService({
    service: 'phone', appModule: app.appModule, host: config.HTTP_HOST, port: config.HTTP_PORT,
    logger: app.logger, shutdown: app.shutdown, watchdog: app.watchdog,
  });
  app.notifier?.ready();
  app.logger.info('phone service started', { port: config.HTTP_PORT, deviceSerialConfigured: config.PHONE_DEVICE_SERIAL !== undefined });
}

main().catch((e: unknown) => {
  console.error(e);
  process.exit(1);
});
```

`v2/services/phone/src/composition/cli.ts`:

```ts
// v2/services/phone/src/composition/cli.ts
import { resolve, join } from 'node:path';
import { createInterface } from 'node:readline/promises';
import { SystemClock, UuidV7Generator } from '@jeeta/kernel';
import type { LeaseGuard } from '@jeeta/contracts';
import { migrateDown, migrateUp, PgAuditLog, PgConsumedEvents, PgProcessedCommands, PrismaUnitOfWork } from '@jeeta/persistence-pg';
import { loadConfig, readSecretFile } from '@jeeta/platform';
import { chooseActiveSerial } from '../domain/device/device-state';
import { RunDoctorUseCase } from '../application/use-cases/run-doctor.use-case';
import { runDoctorCommand } from '../adapters/inbound/cli/doctor.command';
import { AdbCliAdapter } from '../adapters/outbound/adb/adb-cli.adapter';
import { NodeProcessRunner } from '../adapters/outbound/adb/process-runner';
import { HostInspectorAdapter } from '../adapters/outbound/host/host-inspector.adapter';
import { prismaMigrateStatus } from '../adapters/outbound/host/prisma-status';
import { PgDeviceRepository } from '../adapters/outbound/persistence/device.repository.pg';
import { PgDoctorAttestationRepository } from '../adapters/outbound/persistence/doctor-attestation.repository.pg';
import { createPrismaClient } from '../adapters/outbound/persistence/prisma-client';
import type { DeviceRecord } from '../application/ports/device.repository.port';
import { PhoneEnvSchema } from './config';

const USAGE = 'usage: jeeta-phone doctor [--fix] [--no-ask] | jeeta-phone migrate up|down [--steps N]|status';
/** The release root: dist/composition/cli.js → ../.. (holds prisma/, prisma.config.ts and node_modules). */
const SERVICE_DIR = resolve(__dirname, '..', '..');

/** The CLI runs in its own process and so cannot hold the service's in-memory device lease. `doctor --fix` writes
 *  device settings only while the device mode is PAUSED (D185: no flow runs then), under this process-local guard,
 *  which Ctrl-C aborts (Contract addition C14). */
function cliLeaseGuard(controller: AbortController): LeaseGuard {
  return { token: `cli:${process.pid}:1`, signal: controller.signal, isCurrent: () => !controller.signal.aborted };
}

async function doctor(args: readonly string[]): Promise<number> {
  const config = loadConfig(PhoneEnvSchema);
  const fix = args.includes('--fix');
  const clock = new SystemClock();
  const ids = new UuidV7Generator(clock);
  const prisma = createPrismaClient(readSecretFile(config.DATABASE_URL_FILE), { max: 2 });
  const runner = new NodeProcessRunner();
  const adb = new AdbCliAdapter({ adbBin: config.PHONE_ADB_BIN, serverSocket: config.PHONE_ADB_SERVER_SOCKET, runner });
  const devices = new PgDeviceRepository(prisma);
  const controller = new AbortController();
  process.once('SIGINT', () => controller.abort());          // a signal from outside the terminal (kill -INT)
  const rl = createInterface({ input: process.stdin, output: process.stdout });
  // Ctrl-C at a question reaches readline as its own 'SIGINT' event (the terminal is in raw mode), not as a process
  // signal; without a listener readline only pauses and the open question never resolves. Abort the guard and close
  // the interface: the open question and every later one then resolve as "skip" (io.question returns null).
  rl.on('SIGINT', () => { controller.abort(); rl.close(); });
  try {
    const listed = await adb.listDevices(3_000);
    let known: DeviceRecord[] | null = null;
    try {
      known = await devices.list(config.TENANT_ID);
    } catch (e) {
      console.log(`phone database unreachable (${e instanceof Error ? e.message : String(e)}): device rows and attestations cannot be read`);
    }
    const serial = chooseActiveSerial({ configured: config.PHONE_DEVICE_SERIAL ?? null, known: known ?? [], listed: listed.ok ? listed.devices : [] });
    if (!serial) {
      console.log('no device: plug the phone in and accept "Always allow from this computer", then run doctor again');
      return 2;
    }
    if (fix) {
      if (known === null) {
        console.log('doctor --fix needs the phone database to see that the device is PAUSED: start Postgres and run it again');
        return 2;
      }
      const row = known.find((d) => d.serial === serial);
      if (row && row.mode !== 'PAUSED') {
        console.log(`device mode is ${row.mode}: pause the device in the console (Telefon > Duraklat) before doctor --fix`);
        return 2;
      }
    }
    const uow = new PrismaUnitOfWork(prisma, { consumed: new PgConsumedEvents(prisma), processed: new PgProcessedCommands(prisma), clock });
    const useCase = new RunDoctorUseCase({
      tenantId: config.TENANT_ID, clock, ids, adb, uow, audit: new PgAuditLog(prisma),
      host: new HostInspectorAdapter({ runner, systemctlBin: config.PHONE_SYSTEMCTL_BIN }),
      attestations: new PgDoctorAttestationRepository(prisma), adbCallTimeoutMs: config.PHONE_ADB_CALL_TIMEOUT_MS,
    });
    return await runDoctorCommand({
      doctor: useCase, serial, fix, ask: !args.includes('--no-ask'), guard: fix ? cliLeaseGuard(controller) : null, correlationId: ids.next(),
      io: { out: (l) => console.log(l), question: async (p) => { try { return await rl.question(p); } catch { return null; } } },
    });
  } finally {
    rl.close();
    await prisma.$disconnect();
  }
}

async function migrate(args: readonly string[]): Promise<number> {
  const config = loadConfig(PhoneEnvSchema);
  const databaseUrl = readSecretFile(config.DATABASE_URL_FILE);
  const [sub, ...rest] = args;
  if (sub === 'up') {
    await migrateUp({ serviceDir: SERVICE_DIR, env: { DATABASE_URL: databaseUrl } });
    return 0;
  }
  if (sub === 'down') {
    const i = rest.indexOf('--steps');
    const steps = i >= 0 ? Number(rest[i + 1]) : 1;
    if (!Number.isInteger(steps) || steps < 1) { console.log(USAGE); return 64; }
    const report = await migrateDown({ migrationsDir: join(SERVICE_DIR, 'prisma', 'migrations'), databaseUrl, mode: { steps } });
    for (const name of report.reverted) console.log(`reverted ${name}`);
    return 0;
  }
  if (sub === 'status') return prismaMigrateStatus({ runner: new NodeProcessRunner(), serviceDir: SERVICE_DIR, databaseUrl, out: (s) => process.stdout.write(s) });
  console.log(USAGE);
  return 64;
}

async function main(argv: readonly string[]): Promise<number> {
  const [command, ...args] = argv;
  if (command === 'doctor') return doctor(args);
  if (command === 'migrate') return migrate(args);
  console.log(USAGE);
  return 64;
}

main(process.argv.slice(2)).then(
  (code) => process.exit(code),
  (e: unknown) => { console.error(e); process.exit(1); },
);
```

- [ ] **Step 4: Run it and see it pass**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.contract.config.cjs test/component && pnpm exec tsc -b services/phone/tsconfig.build.json`
Expected: `Tests: 7 passed, 7 total`; the build writes `services/phone/dist/composition/main.js` and `cli.js` and prints nothing.

- [ ] **Step 5: Commit**

```bash
git add v2/services/phone/src/composition v2/services/phone/test/support/wait-for.ts v2/services/phone/test/support/phone-test-app.ts \
  v2/services/phone/test/component && git commit -m "feat(v2-phone): wire heartbeat, health, watchdog and shutdown, and prove liveness end to end"
```

### Task 16: The phone's NATS user against the generated permissions

**Files:**
- Test: `v2/services/phone/test/contracts/phone-bus.nats.contract.spec.ts`

**Interfaces:**
- Consumes: `startNats(): Promise<NatsContainer>` (`url`, `seeds: Record<ServiceName, Uint8Array>`, `stop()`; the server runs the configuration GENERATED from the publisher table, plan 01b), `startPostgres`, `createTestSchema`, `requireDocker` from `@jeeta/test-kit`; `createNatsBus`, `NatsMessageBus` (`subscribeHeartbeats`, `request`, `kvPut`, `consume(durable, handler)`) from `@jeeta/bus-nats` (plan 01b); the durable `gateway--phone` on stream `V2_PHONE` (contracts §5.2–§5.4); `phoneTestApp` (Task 15).
- Produces: nothing new — proof that the phone's least-privilege user can do exactly what this plan needs.

What the phone needs from NATS in plan 05: publish `v2.sys.hb.phone` (the monitor receives it), serve
`v2.phone.q.devices` to the gateway, read `v2-control/metaRiskAccepted` (written by auth) without being able to write
it, and publish `phone.device-state-changed` into `V2_PHONE` through the outbox relay.

- [ ] **Step 1: Write the test**

`v2/services/phone/test/contracts/phone-bus.nats.contract.spec.ts`:

```ts
// v2/services/phone/test/contracts/phone-bus.nats.contract.spec.ts
// The phone NATS user against a real nats-server with the GENERATED permissions (contracts §5.7): its heartbeat
// reaches the monitor, the gateway may ask v2.phone.q.devices, it reads v2-control/metaRiskAccepted written by auth,
// it may not write v2-control, and its outbox relay publishes phone.device-state-changed to V2_PHONE.
import { join } from 'node:path';
import { RealScheduler, SystemClock, UuidV7Generator } from '@jeeta/kernel';
import { makeRequest, type EventEnvelope, type Heartbeat, type ServiceName } from '@jeeta/contracts';
import { createNatsBus, type NatsMessageBus } from '@jeeta/bus-nats';
import { createTestSchema, requireDocker, startNats, startPostgres, type NatsContainer, type PgContainer, type TestSchema } from '@jeeta/test-kit';
import { phoneTestApp, type PhoneTestApp } from '../support/phone-test-app';
import { waitFor } from '../support/wait-for';

const TENANT = '01900000-0000-7000-8000-000000000001';
const RISK = JSON.stringify({
  acceptanceId: '01900000-0000-7000-8000-000000000201', operatorId: '01900000-0000-7000-8000-000000000202',
  item: 'META_TERMS_PHONE_CHANNELS', statementVersion: '2026-10-02', acceptedAt: '2026-10-02T10:00:00.000Z',
});
const clock = new SystemClock();
const ids = new UuidV7Generator(clock);
const scheduler = new RealScheduler();
const silent = { debug: () => undefined, info: () => undefined, warn: () => undefined, error: () => undefined };

let nats: NatsContainer;
let pg: PgContainer;
let schema: TestSchema;
let t: PhoneTestApp;
const buses: NatsMessageBus[] = [];
function busFor(service: ServiceName): NatsMessageBus {
  const bus = createNatsBus({ service, instance: `${service}:contract-test`, servers: nats.url, nkeySeed: nats.seeds[service], tenantId: TENANT, clock, ids, scheduler, logger: silent });
  bus.start();
  buses.push(bus);
  return bus;
}

beforeAll(async () => {
  await requireDocker();
  [nats, pg] = await Promise.all([startNats(), startPostgres()]);
  schema = await createTestSchema(pg, { service: 'phone', serviceDir: join(__dirname, '..', '..') });
  const phone = busFor('phone');
  await phone.firstConnect();
  t = phoneTestApp({ bus: phone, databaseUrl: schema.runtimeUrl, schema: schema.schema });
  await t.app.start();
}, 180_000);
afterAll(async () => {
  if (t && !t.app.shutdown.shuttingDown) await t.app.shutdown.shutdown('test end', 0);
  await Promise.all(buses.map((b) => b.close()));
  await schema?.drop();
  await Promise.all([nats?.stop(), pg?.stop()]);
});

describe('phone NATS user (generated permissions)', () => {
  it('its 1 s heartbeat reaches the monitor', async () => {
    const monitor = busFor('monitor');
    const beats: Heartbeat[] = [];
    await monitor.subscribeHeartbeats((hb) => beats.push(hb));
    t.tracker.connect([{ serial: 'SER-A', state: 'device', model: null }]);
    await waitFor(() => beats.some((b) => b.service === 'phone' && b.checks.some((c) => c.name.startsWith('phone.device:'))), 'phone heartbeat with the device check', 15_000);
  });

  it('the gateway may ask v2.phone.q.devices', async () => {
    const gateway = busFor('gateway');
    await gateway.firstConnect();
    const r = await gateway.request('v2.phone.q.devices', makeRequest('v2.phone.q.devices', {}, {
      id: ids.next(), occurredAt: clock.wallNowIso(), tenantId: TENANT, correlationId: ids.next(), causationId: null,
      actor: { kind: 'operator', id: ids.next(), stepUpAt: 0 }, idempotencyKey: null, deadlineAt: new Date(Date.now() + 3_000).toISOString(),
    }));
    expect(r.ok).toBe(true);
  });

  it('reads v2-control/metaRiskAccepted written by auth, and may not write v2-control itself', async () => {
    const auth = busFor('auth');
    await auth.firstConnect();
    await auth.kvPut('v2-control', 'metaRiskAccepted', RISK);
    await waitFor(() => t.app.riskGate.accepted() === true, 'phone read the acceptance', 10_000);
    await expect(t.app.bus.kvPut('v2-control', 'metaRiskAccepted', RISK)).rejects.toBeDefined();
  });

  it('relays phone.device-state-changed to V2_PHONE (the gateway--phone durable sees it)', async () => {
    const gateway = busFor('gateway');
    const seen: EventEnvelope[] = [];
    await gateway.consume('gateway--phone', (event) => { seen.push(event); return Promise.resolve(); });
    t.tracker.push([]);
    await waitFor(() => seen.some((e) => e.type === 'phone.device-state-changed'), 'device-state-changed delivered', 15_000);
  });
});
```

- [ ] **Step 2: Run it**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.contract.config.cjs test/contracts/phone-bus.nats.contract.spec.ts`
Expected: `Tests: 4 passed, 4 total`. The test's negative case is the KV write: it must be rejected. If it is not, or if
one of the positive cases fails with a permissions violation, the permissions generated by plan 01b differ from
contracts §5.7 for user `phone`: fix them there (the publisher table is the single source), never by widening the
phone's user here.

- [ ] **Step 3: Implement**

Nothing to implement in the phone: the subjects, the KV grant and the stream come from `@jeeta/contracts` and plan
01b's generated permissions. This task proves them for the phone.

- [ ] **Step 4: Run the whole contract lane**

Run from `v2/`: `pnpm --filter @jeeta/phone test:contract`
Expected: `Test Suites: 4 passed, 4 total`, `Tests: 19 passed, 19 total`.

- [ ] **Step 5: Commit**

```bash
git add v2/services/phone/test/contracts/phone-bus.nats.contract.spec.ts && git commit -m "feat(v2-phone): prove the phone NATS user against the generated permissions"
```

### Task 17: The phone's architecture-fitness test

**Files:**
- Test: `v2/tools/arch/phone-adb-calls.arch.spec.ts`

**Interfaces:**
- Consumes: `walkFiles(root, opts?): string[]`, `stripComments(source): string`, `importsOf(file): Array<{ specifier: string; typeOnly: boolean }>` from `@jeeta/test-kit` (contracts §3.8, architecture fitness helpers); the arch Jest config `v2/tools/arch/jest.config.cjs` and the root script `arch:test` (plan 01c, contracts §3.9).
- Produces: the detector `phone-adb-calls.arch.spec.ts` (6 tests) in the architecture lane.

Plan 01c's detectors cover every service generically (core imports, single import sites, migration pairs, env
parity, test data). This file adds the phone's own rules (spec §13.2 rules 1 and 5; spec §7.5 "adb çağrıları"):
`domain/` and `application/` import only their layers and the core packages; `node:child_process` only in the adb and
host adapters, only as `spawn`, from one file, never with `shell: true`; no `'shell'` argv word, no `input text`;
the literal `'exec-out'` only in `adb-cli.adapter.ts`; no relative import leaves the service.

- [ ] **Step 1: Write the test**

`v2/tools/arch/phone-adb-calls.arch.spec.ts`:

```ts
// v2/tools/arch/phone-adb-calls.arch.spec.ts — the phone service's own fitness rules (plan 05): spec §13.2 rules 1
// and 5, spec §7.5 "adb çağrıları", contracts §3.9 and §6.5(e). Scans services/phone/src (specs excluded).
import { readFileSync } from 'node:fs';
import { dirname, isAbsolute, join, posix, relative, sep } from 'node:path';
import { importsOf, stripComments, walkFiles } from '@jeeta/test-kit';

const V2 = join(__dirname, '..', '..');
const SRC = join(V2, 'services', 'phone', 'src');
const toRel = (f: string): string => relative(V2, isAbsolute(f) ? f : join(SRC, f)).split(sep).join('/');
const FILES = walkFiles(SRC, { extensions: ['.ts'], ignore: [/\.spec\.ts$/, /[\\/]generated[\\/]/] }).map(toRel).sort();
const code = (rel: string): string => stripComments(readFileSync(join(V2, rel), 'utf8'));
const CORE_PACKAGES = new Set(['@jeeta/kernel', '@jeeta/contracts', '@jeeta/bus', '@jeeta/persistence']);
const ADB_DIR = 'services/phone/src/adapters/outbound/adb/';
const HOST_DIR = 'services/phone/src/adapters/outbound/host/';

describe('phone fitness rules (plan 05)', () => {
  it('scans the phone sources', () => {
    expect(FILES).toContain('services/phone/src/adapters/outbound/adb/adb-cli.adapter.ts');
    expect(FILES.some((f) => f.includes('/generated/'))).toBe(false);
  });

  it('domain/ imports only domain/ and the core packages; application/ only domain/, application/ and them', () => {
    const bad: string[] = [];
    for (const f of FILES) {
      const layer = /^services\/phone\/src\/(domain|application)\//.exec(f)?.[1];
      if (!layer) continue;
      for (const { specifier } of importsOf(join(V2, f))) {
        if (!specifier.startsWith('.')) {
          if (!CORE_PACKAGES.has(specifier)) bad.push(`${f} → ${specifier}`);
          continue;
        }
        const target = posix.normalize(posix.join(posix.dirname(f), specifier));
        const allowed = layer === 'domain' ? ['services/phone/src/domain/'] : ['services/phone/src/domain/', 'services/phone/src/application/'];
        if (!allowed.some((a) => `${target}/`.startsWith(a) || target.startsWith(a))) bad.push(`${f} → ${specifier}`);
      }
    }
    expect(bad).toEqual([]);
  });

  it('node:child_process is imported only by the adb and host adapters (spec §13.2 rule 5)', () => {
    const bad = FILES.filter((f) => importsOf(join(V2, f)).some((i) => /^(node:)?child_process$/.test(i.specifier)))
      .filter((f) => !f.startsWith(ADB_DIR) && !f.startsWith(HOST_DIR));
    expect(bad).toEqual([]);
  });

  it('child_process is used only as `spawn`, from one file, never with a shell', () => {
    const named = FILES.flatMap((f) => [...code(f).matchAll(/import\s+(?:type\s+)?\{([^}]*)\}\s+from\s+['"](?:node:)?child_process['"]/g)]
      .flatMap((m) => (m[1] ?? '').split(',').map((n) => n.trim().replace(/^type\s+/, '')).filter((n) => n !== '').map((n) => `${f}: ${n}`)));
    expect(named).toEqual(['services/phone/src/adapters/outbound/adb/process-runner.ts: spawn']);
    expect(FILES.filter((f) => /import\s+\*\s+as\s+\w+\s+from\s+['"](?:node:)?child_process['"]|require\(\s*['"](?:node:)?child_process['"]\s*\)/.test(code(f)))).toEqual([]);
    expect(FILES.filter((f) => /shell\s*:\s*true/.test(code(f)))).toEqual([]);
  });

  it('adb is driven through exec-out only: no `adb shell`, no `input text` (spec §7.5)', () => {
    expect(FILES.filter((f) => /['"`]shell['"`]/.test(code(f)))).toEqual([]);
    expect(FILES.filter((f) => /['"`]input['"`]\s*,\s*['"`]text['"`]|input text/.test(code(f)))).toEqual([]);
    expect(FILES.filter((f) => /['"`]exec-out['"`]/.test(code(f)))).toEqual(['services/phone/src/adapters/outbound/adb/adb-cli.adapter.ts']);
  });

  it('no relative import leaves the phone service', () => {
    const bad: string[] = [];
    for (const f of FILES) {
      for (const { specifier } of importsOf(join(V2, f))) {
        if (!specifier.startsWith('.')) continue;
        const target = toRel(join(dirname(join(V2, f)), specifier));
        if (!target.startsWith('services/phone/')) bad.push(`${f} → ${specifier}`);
      }
    }
    expect(bad).toEqual([]);
  });
});
```

- [ ] **Step 2: Prove it can fail**

Append these three lines to `v2/services/phone/src/domain/device/screen.ts`:

```ts
import { spawn } from 'node:child_process';
import { AdbCliAdapter } from '../../adapters/outbound/adb/adb-cli.adapter';
export const x = (): unknown => [spawn, AdbCliAdapter, ['shell', 'input', 'text']];
```

Run from `v2/`: `pnpm arch:test phone-adb-calls`
Expected: FAIL — `Tests: 4 failed, 2 passed, 6 total` (core imports, child_process site, spawn site, exec-out rule). Then remove the three lines again: `git checkout v2/services/phone/src/domain/device/screen.ts`.

- [ ] **Step 3: Implement**

Nothing: the phone sources of Tasks 1–15 already satisfy the rules.

- [ ] **Step 4: Run it and see it pass**

Run from `v2/`: `pnpm arch:test phone-adb-calls && pnpm arch`
Expected: `Tests: 6 passed, 6 total`; dependency-cruiser prints `✔ no dependency violations found`.

- [ ] **Step 5: Commit**

```bash
git add v2/tools/arch/phone-adb-calls.arch.spec.ts && git commit -m "feat(v2-phone): add the phone's fitness rules for adb calls and core imports"
```

### Task 18: The emulator lane

**Files:**
- Test: `v2/services/phone/test/emulator/adb.emulator.spec.ts`
- Modify: `.github/workflows/v2-ci.yml` (plan 01c Task 15; append the job `emulator`)

**Interfaces:**
- Consumes: `AdbCliAdapter`, `NodeProcessRunner` (Task 8), `AdbSocketDeviceTracker` (Task 9), the parsers and markers (Task 3), `RealScheduler` (`@jeeta/kernel`); plan 01c Task 15 — `.github/workflows/v2-ci.yml` (workflow `v2 CI`, `defaults.run` = `shell: bash`, `working-directory: v2`; every job starts with `actions/checkout@v5` then `./.github/actions/v2-setup`, which sets up Node 24.21.0, pnpm through corepack, the frozen install and `pnpm generate`) and `checkCiWorkflows(repoRoot: string): number` in `v2/tools/arch/src/rules/ci.ts` (run by `pnpm arch:test`); the GitHub action `reactivecircus/android-emulator-runner` v2.38.0 pinned by commit `a421e43855164a8197daf9d8d40fe71c6996bb0d`.
- Produces: the job `emulator` of `.github/workflows/v2-ci.yml` (check `v2-ci / emulator`, shown by GitHub as `v2 CI / emulator`; spec §13.1 layer 3, §13.3; contracts D321), which always reports a result: its third step (`id: phone`) sets the output `changed` to `true` when the push or pull request changes `v2/services/phone/**`, on every `jeeta2-*` tag, on a manual run and whenever the base commit cannot be read, else `false`; every later step carries `if: steps.phone.outputs.changed == 'true'`; the step `Pinned platform-tools 37.0.1` exports `PINNED_ADB`; env of the spec: `PHONE_TEST_ADB_BIN`, `PHONE_TEST_SERIAL`, `PHONE_TEST_ADB_PORT`. Plan 11 Task 41 replaces this job whole under the same id `emulator` (contracts D321 "extended by plan 11"): it keeps the first three steps — `actions/checkout@v5`, `./.github/actions/v2-setup` and the step `id: phone` with its output `changed` — and only widens that step's diff pathspec from `services/phone` to `services/phone deploy/host/phone/appium` (this plan's Appium lock, Task 20); so the job id, the step id `phone`, the output name `changed`, the `if:` condition and `PINNED_ADB` must stay exactly as written here. Plan 10 adds `emulator` to `release.needs` (its Task 20 actionlint step and `ci-workflow.spec.ts` need this job to exist first; if `release` already exists, Step 3 below adds it).

The adapter against a real Android 14 emulator: the metacharacter text arrives byte-identical through `exec-out`;
a first argument that is not a command word never reaches the device shell; every vitals read finds its marker
and parses; the notification header marker is present and a `MessagingStyle` text comes back verbatim; a failed
`am start` exits 0 and only the marker tells; `host:track-devices` reports the emulator; with no server on a port the
client reports `SERVER_UNREACHABLE` and starts no rival. Never a real account, never a Meta app. The lane is the job
`emulator` of plan 01c's `.github/workflows/v2-ci.yml`, not a workflow of its own (contracts D321, spec §13.3): plan
10's `release` job can only `need` a job of the same workflow. It always reports a result — on a push or pull request
that does not touch `v2/services/phone/**` its device steps are skipped and the job is green; on a `jeeta2-*` tag it
always runs — so that `release` can need it, and when its device steps run, a missing emulator fails them (spec §13.1).
Like every job of `v2-ci.yml` it starts with `actions/checkout@v5` then `./.github/actions/v2-setup`, which the
architecture lane's `checkCiWorkflows` enforces.

- [ ] **Step 1: Write the test**

`v2/services/phone/test/emulator/adb.emulator.spec.ts`:

```ts
// v2/services/phone/test/emulator/adb.emulator.spec.ts
// Emulator lane (spec §13.1 layer 3): the adb adapter against a real Android emulator. Never a real account, never
// a Meta app. Fails — never skips — when the emulator is missing.
import { createConnection } from 'node:net';
import { RealScheduler } from '@jeeta/kernel';
import type { AdbDeviceEntry, LeaseGuard } from '@jeeta/contracts';
import { AdbCliAdapter } from '../../src/adapters/outbound/adb/adb-cli.adapter';
import { AdbSocketDeviceTracker } from '../../src/adapters/outbound/adb/adb-device-tracker.adapter';
import { NodeProcessRunner } from '../../src/adapters/outbound/adb/process-runner';
import { parseBatteryDump } from '../../src/domain/device/battery';
import { parseConnectivity } from '../../src/domain/device/connectivity';
import { parseForegroundPackage } from '../../src/domain/device/foreground';
import { AM_START_OK_MARKER, BATTERY_MARKER, CONNECTIVITY_MARKER, DEVICEIDLE_SCREEN_MARKER, THERMAL_MARKER, WINDOW_FOCUS_MARKER } from '../../src/domain/device/markers';
import { parseScreenOn } from '../../src/domain/device/screen';
import { parseThermalStatus } from '../../src/domain/device/thermal';
import { NOTIFICATION_DUMP_MARKER } from '../../src/domain/notifications/markers';

const ADB_BIN = process.env['PHONE_TEST_ADB_BIN'];
const SERIAL = process.env['PHONE_TEST_SERIAL'];
const PORT = Number(process.env['PHONE_TEST_ADB_PORT'] ?? '5037');
if (!ADB_BIN || !SERIAL) throw new Error('emulator lane: PHONE_TEST_ADB_BIN and PHONE_TEST_SERIAL must be set (spec §13.1: fail, never skip)');

const runner = new NodeProcessRunner();
const adb = new AdbCliAdapter({ adbBin: ADB_BIN, serverSocket: `tcp:localhost:${PORT}`, runner });
const guard: LeaseGuard = { token: 'emulator:1', signal: new AbortController().signal, isCurrent: () => true };
const serial = SERIAL;
const TEXT = "a;b 'c' $(id) & \"d\" \\e\nf ğüşıöçİ 😀 `uname` | > /x * $HOME %s";

describe('AdbCliAdapter on an emulator (contracts §6.5(e) "adb calling rules")', () => {
  it('talks to the adb server over the host protocol and sees the emulator as a device', async () => {
    expect(await adb.serverVersion(2_000)).toMatchObject({ ok: true });
    const list = await adb.listDevices(2_000);
    expect(list.ok && list.devices.find((d) => d.serial === serial)?.state).toBe('device');
  });

  it('a text with shell metacharacters, a newline, Turkish letters and an emoji reaches the device byte-identical', async () => {
    const r = await adb.execOut({ serial, args: ['printf', '%s', TEXT], timeoutMs: 10_000, successMarker: null }, guard);
    expect(r.ok && [...r.stdout]).toEqual([...new TextEncoder().encode(TEXT)]);
  });

  it('a first argument that is not a command word never reaches the device shell', async () => {
    expect(await adb.execOut({ serial, args: ['printf %s; echo INJECTED'], timeoutMs: 10_000, successMarker: null }, guard))
      .toMatchObject({ ok: false, code: 'SPAWN_FAILED' });
  });

  it('every device read of the 1 s tick has its marker and parses', async () => {
    const read = async (args: string[], marker: string | RegExp | null): Promise<string> => {
      const r = await adb.execOut({ serial, args, timeoutMs: 10_000, successMarker: marker }, null);
      if (!r.ok) throw new Error(`${args.join(' ')}: ${r.code} ${r.message}`);
      return r.text;
    };
    expect((await read(['getprop', 'sys.boot_completed'], null)).trim()).toBe('1');
    expect(parseBatteryDump(await read(['dumpsys', 'battery'], BATTERY_MARKER))?.pct).toEqual(expect.any(Number));
    expect(parseThermalStatus(await read(['dumpsys', 'thermalservice'], THERMAL_MARKER))).not.toBeNull();
    expect(parseScreenOn(await read(['dumpsys', 'deviceidle'], DEVICEIDLE_SCREEN_MARKER))).toEqual(expect.any(Boolean));
    expect(parseForegroundPackage(await read(['dumpsys', 'window', 'displays'], WINDOW_FOCUS_MARKER)).readable).toBe(true);
    expect(parseConnectivity(await read(['dumpsys', 'connectivity'], CONNECTIVITY_MARKER))).not.toBeNull();
  });

  it('the notification dump header is the marker, and a MessagingStyle text comes back verbatim', async () => {
    const posted = await adb.execOut({ serial, args: ['cmd', 'notification', 'post', '-S', 'messaging', '--conversation', 'Deneme', '--message', `Probe:${TEXT}`, 'jeeta-emulator', 'x'], timeoutMs: 10_000, successMarker: /[\s\S]*/ }, guard);
    expect(posted.ok).toBe(true);
    await new Promise((r) => setTimeout(r, 1_500));
    const dump = await adb.execOut({ serial, args: ['dumpsys', 'notification', '--noredact', 'p', 'com.android.shell'], timeoutMs: 10_000, successMarker: NOTIFICATION_DUMP_MARKER }, null);
    expect(dump.ok).toBe(true);
    expect(dump.ok && dump.text.includes(`text=${TEXT.split('\n')[0] ?? ''}`)).toBe(true);
  });

  it('exec-out exits 0 on a failed `am start`: only the success marker tells', async () => {
    expect(await adb.execOut({ serial, args: ['am', 'start', '-W', '-n', 'com.example.nosuch/.Main'], timeoutMs: 10_000, successMarker: AM_START_OK_MARKER }, guard))
      .toMatchObject({ ok: false, code: 'MARKER_MISSING' });
  });

  it('host:track-devices reports the emulator', async () => {
    const lists: Array<ReadonlyArray<AdbDeviceEntry>> = [];
    const tracker = new AdbSocketDeviceTracker({ port: PORT, scheduler: new RealScheduler() });
    tracker.start({ onDevices: (d) => lists.push(d), onConnection: () => undefined });
    const end = Date.now() + 5_000;
    while (lists.length === 0 && Date.now() < end) await new Promise((r) => setTimeout(r, 50));
    await tracker.stop();
    expect(lists[0]?.find((d) => d.serial === serial)?.state).toBe('device');
  });

  it('with no server on the port the CLI reports SERVER_UNREACHABLE and never starts a rival server', async () => {
    const unused = PORT + 7;
    const lonely = new AdbCliAdapter({ adbBin: ADB_BIN, serverSocket: `tcp:localhost:${unused}`, runner });
    expect(await lonely.execOut({ serial, args: ['getprop', 'ro.build.version.sdk'], timeoutMs: 10_000, successMarker: null }, null))
      .toMatchObject({ ok: false, code: 'SERVER_UNREACHABLE' });
    const refused = await new Promise<boolean>((resolve) => {
      const s = createConnection({ host: '127.0.0.1', port: unused });
      s.on('connect', () => { s.destroy(); resolve(false); });
      s.on('error', () => resolve(true));
    });
    expect(refused).toBe(true);
  });
});
```

- [ ] **Step 2: Run it and see it fail without an emulator**

Run from `v2/`: `pnpm --filter @jeeta/phone test:emulator`
Expected: FAIL with `emulator lane: PHONE_TEST_ADB_BIN and PHONE_TEST_SERIAL must be set (spec §13.1: fail, never skip)`.

- [ ] **Step 3: Implement the lane**

In `.github/workflows/v2-ci.yml` (plan 01c Task 15; plan 04 appended `console`), append to `jobs:`, after the last job
and at the same indentation:

```yaml
  emulator:
    # spec §13.1 layer 3: the phone's adb adapter against a real Android emulator (contracts D321). The job always
    # reports a result, so plan 10's release job can need it; its device steps run only when the run changes
    # v2/services/phone/**, and always on a jeeta2-* tag or a manual run. When they run, they fail — never skip — if the
    # emulator does not come up. Never a real account, never a Meta app.
    name: emulator
    runs-on: ubuntu-24.04
    timeout-minutes: 45
    steps:
      - uses: actions/checkout@v5
      - uses: ./.github/actions/v2-setup
      - name: Does this run change the phone service?
        id: phone
        env:
          EVENT: ${{ github.event_name }}
          REF: ${{ github.ref }}
          BASE: ${{ github.event_name == 'pull_request' && github.event.pull_request.base.sha || github.event.before }}
        # Runs from v2/ (defaults.run.working-directory), so the pathspec is services/phone. Every doubt runs the lane:
        # a tag, a manual run, a first push (no base), a base that cannot be fetched, a diff that errors.
        run: |
          if [[ "$REF" == refs/tags/jeeta2-* || "$EVENT" == workflow_dispatch || -z "$BASE" || "$BASE" =~ ^0+$ ]]; then
            echo 'changed=true' >> "$GITHUB_OUTPUT"; echo 'emulator lane required: tag, manual run or no base commit'; exit 0
          fi
          if ! git fetch --no-tags --depth=1 origin "$BASE"; then
            echo 'changed=true' >> "$GITHUB_OUTPUT"; echo "emulator lane required: base $BASE cannot be fetched"; exit 0
          fi
          if git diff --quiet "$BASE" HEAD -- services/phone; then
            echo 'changed=false' >> "$GITHUB_OUTPUT"; echo 'v2/services/phone unchanged: the device steps are not required (spec §13.1)'
          else
            echo 'changed=true' >> "$GITHUB_OUTPUT"; echo 'emulator lane required: v2/services/phone changed'
          fi
      # The pinned adb lives in its own directory: the emulator action installs the SDK's platform-tools itself (any
      # version), so the test does not rely on $ANDROID_HOME/platform-tools. Before the tests the pinned client replaces
      # whatever adb server the action started (a client of another version would kill it mid-test, contracts C1).
      - name: Pinned platform-tools 37.0.1 (the same adb as the machine, contracts §6.5(i))
        if: steps.phone.outputs.changed == 'true'
        working-directory: ${{ runner.temp }}
        run: |
          curl -fsSLO https://dl.google.com/android/repository/platform-tools_r37.0.1-linux.zip
          unzip -q platform-tools_r37.0.1-linux.zip -d pinned
          ./pinned/platform-tools/adb version | grep -q '^Version 37\.0\.1-'
          echo "PINNED_ADB=$RUNNER_TEMP/pinned/platform-tools/adb" >> "$GITHUB_ENV"
      - name: Enable KVM
        if: steps.phone.outputs.changed == 'true'
        run: |
          echo 'KERNEL=="kvm", GROUP="kvm", MODE="0666", OPTIONS+="static_node=kvm"' | sudo tee /etc/udev/rules.d/99-kvm4all.rules
          sudo udevadm control --reload-rules
          sudo udevadm trigger --name-match=kvm
      - name: Emulator lane (Android 14, API 34)
        if: steps.phone.outputs.changed == 'true'
        uses: reactivecircus/android-emulator-runner@a421e43855164a8197daf9d8d40fe71c6996bb0d # v2.38.0
        with:
          api-level: 34
          arch: x86_64
          target: google_apis
          disable-animations: true
          emulator-options: -no-window -no-audio -no-boot-anim -gpu swiftshader_indirect -no-snapshot
          working-directory: v2
          script: |
            "$ANDROID_HOME/platform-tools/adb" kill-server || true
            "$PINNED_ADB" start-server
            "$PINNED_ADB" -s emulator-5554 wait-for-device
            "$PINNED_ADB" version | grep -q '^Version 37\.0\.1-'
            PHONE_TEST_ADB_BIN="$PINNED_ADB" PHONE_TEST_SERIAL=emulator-5554 PHONE_TEST_ADB_PORT=5037 pnpm --filter @jeeta/phone test:emulator
```

In the header comment of the workflow, replace `emulator (plan 11,` with `emulator (plan 05, extended by plan 11,`.
If that comment reads differently, leave the comment as it is. If a job `release` already exists in the file (plan 10
ran first), add `emulator` to the end of its `needs:` list, or plan 10's `ci-workflow.spec.ts` fails.

- [ ] **Step 4: Run it and see it pass**

The workflow guard first — run from `v2/`: `pnpm exec jest --config tools/arch/jest.config.cjs ci-workflow`
Expected: PASS `tools/arch/ci-workflow.arch.spec.ts` and exit 0 (the new job starts with `actions/checkout@v5` then
`./.github/actions/v2-setup` and has no `continue-on-error`, `--if-present` or `--passWithNoTests`).

Then the lane locally, with an Android 14 (API 34) emulator booted (`emulator -avd <name> -no-window`) and the pinned
adb unpacked at `$PINNED_ADB` (`"$PINNED_ADB" version` prints `Version 37.0.1-…`), run from `v2/`:

```bash
"$PINNED_ADB" kill-server; "$PINNED_ADB" start-server && "$PINNED_ADB" -s emulator-5554 wait-for-device
PHONE_TEST_ADB_BIN="$PINNED_ADB" PHONE_TEST_SERIAL=emulator-5554 PHONE_TEST_ADB_PORT=5037 pnpm --filter @jeeta/phone test:emulator
```

Expected: `Tests: 8 passed, 8 total`. Then push the branch: the workflow `v2 CI` runs, its job `emulator`
(`v2-ci / emulator`) prints `emulator lane required: v2/services/phone changed` in the step `Does this run change the
phone service?` (the branch changes `v2/services/phone/**`), runs the device steps and ends green.

- [ ] **Step 5: Commit**

```bash
git add v2/services/phone/test/emulator .github/workflows/v2-ci.yml \
  && git commit -m "feat(v2-phone): run the adb adapter against an Android emulator in CI"
```

### Task 19: Host units and host rules

**Files:**
- Create: `v2/deploy/systemd/jeeta-adb.service`, `jeeta-appium.service`, `jeeta-phone.service`, `jeeta-phone-firewall.service` (under `v2/deploy/systemd/`)
- Create: `v2/deploy/host/polkit/50-jeeta-phone.rules`, `v2/deploy/host/udev/51-jeeta-phone.rules`, `v2/deploy/host/nftables/jeeta-phone.nft`, `v2/deploy/host/bin/jeeta-phone`
- Test: `v2/services/phone/test/deploy/host-files.spec.ts`

**Interfaces:**
- Consumes: `SHUTDOWN_BUDGET_MS`, `STOP_GRACE_EXTRA_MS` from `@jeeta/contracts` (plan 01a; `TimeoutStopSec` = 60 s + 5 s); `PhoneEnvSchema` (Task 1); `evaluateFirewallRule` (Task 7); the unit texts of contracts §6.5(i) and Contract additions C12 (Appium layout) and C13 (firewall unit).
- Produces: the four units, the polkit rule (restart of exactly `jeeta-adb.service` and `jeeta-appium.service` by `jeeta-phone`), the udev rule (device node, autosuspend off, `authorized` group-writable), the nftables table `inet jeeta_phone`, and the CLI wrapper `/usr/local/bin/jeeta-phone` (honours `JEETA_PHONE_RELEASE_DIR`, used by Task 20).

`jeeta-adb.service` and `jeeta-phone.service` are contracts §6.5(i) verbatim with a header comment, plus
`StateDirectoryMode=0700` after `StateDirectory=` in all three units: the §6.5(i) host-layout table gives every
`/var/lib/jeeta-phone/state/<unit>` mode 0700 (spec §10.5), and without the line systemd creates a state directory
0755;
`jeeta-appium.service` differs only in `APPIUM_HOME` (C12: Appium 3.8.0 refuses a read-only `APPIUM_HOME`); the
firewall unit is C13. The udev rule is for a Google Pixel (`idVendor` `18d1`, spec §12.2); the runbook says how to
change it for another make.

- [ ] **Step 1: Write the failing test**

`v2/services/phone/test/deploy/host-files.spec.ts`:

```ts
// v2/services/phone/test/deploy/host-files.spec.ts
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { SHUTDOWN_BUDGET_MS, STOP_GRACE_EXTRA_MS } from '@jeeta/contracts';
import { PhoneEnvSchema } from '../../src/composition/config';
import { evaluateFirewallRule } from '../../src/domain/doctor/doctor-checks';

const V2 = join(__dirname, '..', '..', '..', '..');
const DEPLOY = join(V2, 'deploy');
const read = (p: string): string => readFileSync(join(DEPLOY, p), 'utf8');

/** "Key=value" lines of a unit file (repeated keys collected in order). */
function unit(path: string): Map<string, string[]> {
  const out = new Map<string, string[]>();
  for (const line of read(path).split('\n')) {
    const m = /^([A-Za-z]+)=(.*)$/.exec(line);
    if (m?.[1] !== undefined && m[2] !== undefined) out.set(m[1], [...(out.get(m[1]) ?? []), m[2]]);
  }
  return out;
}
const one = (u: Map<string, string[]>, key: string): string | undefined => u.get(key)?.[0];

describe('host units (contracts §6.5(i), spec §10.5, §12.1)', () => {
  const files = ['systemd/jeeta-adb.service', 'systemd/jeeta-appium.service', 'systemd/jeeta-phone.service'];
  it.each(files)('%s runs as jeeta-phone, restarts forever and is sandboxed', (f) => {
    const u = unit(f);
    expect(one(u, 'User')).toBe('jeeta-phone');
    expect(one(u, 'Group')).toBe('jeeta-phone');
    expect(one(u, 'Restart')).toBe('always');
    expect(one(u, 'RestartSec')).toBe('2');
    expect(one(u, 'StartLimitIntervalSec')).toBe('0');
    expect(one(u, 'ProtectSystem')).toBe('strict');
    expect(one(u, 'ProtectHome')).toBe('yes');
    expect(one(u, 'NoNewPrivileges')).toBe('yes');
    expect(one(u, 'PrivateTmp')).toBe('yes');
    expect(one(u, 'StateDirectory')).toMatch(/^jeeta-phone\/state\/(adb|appium|phone)$/);
    expect(one(u, 'StateDirectoryMode')).toBe('0700');      // systemd's default is 0755 (contracts §6.5(i): 0700)
    expect(one(u, 'Environment')).toBe('HOME=/var/lib/jeeta-phone/home');
  });
  it('adb listens on localhost only, never with -a', () => {
    const exec = one(unit('systemd/jeeta-adb.service'), 'ExecStart') ?? '';
    expect(exec).toBe('/opt/jeeta-phone/android-sdk/platform-tools/adb -L tcp:localhost:5037 server nodaemon');
    expect(exec).not.toMatch(/\s-a(\s|$)/);
  });
  it('Appium binds 127.0.0.1:4723 with a writable APPIUM_HOME in its own state directory', () => {
    const u = unit('systemd/jeeta-appium.service');
    expect(one(u, 'ExecStart')).toBe('/opt/jeeta-phone/node/bin/node /opt/jeeta-phone/appium/node_modules/appium/index.js --address 127.0.0.1 --port 4723 --base-path /');
    expect(u.get('Environment')).toContain('APPIUM_HOME=/var/lib/jeeta-phone/state/appium');
  });
  it('the phone service is Type=notify with the watchdog and the 60 s + 5 s stop budget', () => {
    const u = unit('systemd/jeeta-phone.service');
    expect(one(u, 'Type')).toBe('notify');
    expect(one(u, 'NotifyAccess')).toBe('all');
    expect(one(u, 'WatchdogSec')).toBe('30');
    expect(Number(one(u, 'TimeoutStopSec'))).toBe((SHUTDOWN_BUDGET_MS.phone + STOP_GRACE_EXTRA_MS) / 1000);
    expect(one(u, 'ReadWritePaths')).toBe('/var/lib/jeeta-phone/evidence');
    expect(one(u, 'EnvironmentFile')).toBe('/etc/jeeta/phone/phone.env');
  });
});

describe('phone.env.example (spec §13.2 rule 10)', () => {
  it('declares exactly the PhoneEnvSchema keys ("#KEY=" = optional and unset)', () => {
    const keys = read('env/phone.env.example').split('\n').map((l) => /^#?([A-Z][A-Z0-9_]*)=/.exec(l)?.[1]).filter((k): k is string => k !== undefined);
    expect([...keys].sort()).toEqual(Object.keys(PhoneEnvSchema.shape).sort());
  });
  it('holds no secret value: every secret is a *_FILE path', () => {
    const text = read('env/phone.env.example');
    expect(text).not.toMatch(/postgresql:\/\/|SU[A-Z2-7]{40,}|:[A-Za-z0-9+/]{43}=/);
  });
});

describe('host rules', () => {
  it('polkit allows jeeta-phone to restart exactly the two units', () => {
    const rule = read('host/polkit/50-jeeta-phone.rules');
    expect(rule).toContain("subject.user !== 'jeeta-phone'");
    expect(rule).toContain("(unit === 'jeeta-adb.service' || unit === 'jeeta-appium.service') && verb === 'restart'");
  });
  it('nftables lets only jeeta-phone reach 5037 and 4723', () => {
    expect(read('host/nftables/jeeta-phone.nft')).toContain('oifname "lo" tcp dport { 5037, 4723 } meta skuid != "jeeta-phone" reject with tcp reset');
  });
  it('the firewall table is loaded by its own oneshot unit before adb and Appium, never by nftables.service', () => {
    const u = unit('systemd/jeeta-phone-firewall.service');
    expect(one(u, 'Type')).toBe('oneshot');
    expect(one(u, 'RemainAfterExit')).toBe('yes');
    expect(one(u, 'ExecStart')).toBe('/usr/sbin/nft -f /etc/nftables.d/jeeta-phone.nft');
    expect(one(u, 'Before')).toContain('jeeta-adb.service');
    expect(one(u, 'Before')).toContain('jeeta-appium.service');
    expect(read('host/nftables/jeeta-phone.nft')).not.toContain('flush ruleset');
  });
  it('the doctor recognises the shipped rule file (an edit of either side cannot leave doctor reporting drift forever)', () => {
    expect(evaluateFirewallRule({ unitActive: true, ruleFile: read('host/nftables/jeeta-phone.nft') })).toEqual({ ok: true, observed: 'installed, loaded' });
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs test/deploy/host-files.spec.ts`
Expected: FAIL with `ENOENT: no such file or directory, open` … `deploy/systemd/jeeta-adb.service`.

- [ ] **Step 3: Implement**

`v2/deploy/systemd/jeeta-adb.service`:

```ini
# v2/deploy/systemd/jeeta-adb.service — contracts §6.5(i), spec §10.5, §12.1. Installed by v2/deploy/host/phone/install-phone-host.sh.
[Unit]
Description=Jeeta v2 adb server (localhost only)
StartLimitIntervalSec=0
[Service]
User=jeeta-phone
Group=jeeta-phone
Environment=HOME=/var/lib/jeeta-phone/home
ExecStart=/opt/jeeta-phone/android-sdk/platform-tools/adb -L tcp:localhost:5037 server nodaemon
Restart=always
RestartSec=2
ProtectSystem=strict
ProtectHome=yes
PrivateTmp=yes
NoNewPrivileges=yes
StateDirectory=jeeta-phone/state/adb
StateDirectoryMode=0700
[Install]
WantedBy=multi-user.target
```

`v2/deploy/systemd/jeeta-appium.service`:

```ini
# v2/deploy/systemd/jeeta-appium.service — contracts §6.5(i) with plan 05's proven Appium layout: the Appium 3.8.0
# package is read-only under /opt/jeeta-phone/appium; APPIUM_HOME (drivers + Appium's manifest cache) must be writable
# by the running user (Appium 3.8.0 refuses to start otherwise), so it is the unit's own StateDirectory.
[Unit]
Description=Jeeta v2 Appium (127.0.0.1:4723)
After=jeeta-adb.service
Wants=jeeta-adb.service
StartLimitIntervalSec=0
[Service]
User=jeeta-phone
Group=jeeta-phone
Environment=HOME=/var/lib/jeeta-phone/home
Environment=APPIUM_HOME=/var/lib/jeeta-phone/state/appium
Environment=ANDROID_HOME=/opt/jeeta-phone/android-sdk
Environment=ADB_SERVER_SOCKET=tcp:localhost:5037
ExecStart=/opt/jeeta-phone/node/bin/node /opt/jeeta-phone/appium/node_modules/appium/index.js --address 127.0.0.1 --port 4723 --base-path /
Restart=always
RestartSec=2
ProtectSystem=strict
ProtectHome=yes
PrivateTmp=yes
NoNewPrivileges=yes
StateDirectory=jeeta-phone/state/appium
StateDirectoryMode=0700
[Install]
WantedBy=multi-user.target
```

`v2/deploy/systemd/jeeta-phone.service`:

```ini
# v2/deploy/systemd/jeeta-phone.service — contracts §6.5(i). Type=notify + WatchdogSec fed by @jeeta/platform (D80);
# TimeoutStopSec = SHUTDOWN_BUDGET_MS.phone (60 s) + STOP_GRACE_EXTRA_MS (5 s).
[Unit]
Description=Jeeta v2 phone service (127.0.0.1:4130)
After=jeeta-adb.service jeeta-appium.service network-online.target
Wants=jeeta-adb.service jeeta-appium.service
StartLimitIntervalSec=0
[Service]
Type=notify
NotifyAccess=all
User=jeeta-phone
Group=jeeta-phone
Environment=HOME=/var/lib/jeeta-phone/home
EnvironmentFile=/etc/jeeta/phone/phone.env
ExecStart=/opt/jeeta-phone/node/bin/node /opt/jeeta-phone/current/dist/composition/main.js
WatchdogSec=30
TimeoutStopSec=65
KillSignal=SIGTERM
Restart=always
RestartSec=2
ProtectSystem=strict
ProtectHome=yes
PrivateTmp=yes
NoNewPrivileges=yes
StateDirectory=jeeta-phone/state/phone
StateDirectoryMode=0700
ReadWritePaths=/var/lib/jeeta-phone/evidence
[Install]
WantedBy=multi-user.target
```

`v2/deploy/systemd/jeeta-phone-firewall.service`:

```ini
# v2/deploy/systemd/jeeta-phone-firewall.service — plan 05 (Contract addition): loads ONLY the jeeta_phone nftables
# table at boot, before adb and Appium listen (spec §10.5). nftables.service is deliberately not used: the stock
# /etc/nftables.conf starts with `flush ruleset`, which would also wipe Docker's rules on every reload.
[Unit]
Description=Jeeta v2 phone firewall (only jeeta-phone may reach 127.0.0.1:5037 and :4723)
DefaultDependencies=no
Before=network-pre.target jeeta-adb.service jeeta-appium.service
Wants=network-pre.target
[Service]
Type=oneshot
RemainAfterExit=yes
ExecStart=/usr/sbin/nft -f /etc/nftables.d/jeeta-phone.nft
ExecStop=/usr/sbin/nft delete table inet jeeta_phone
[Install]
WantedBy=multi-user.target
```

`v2/deploy/host/polkit/50-jeeta-phone.rules`:

```js
// v2/deploy/host/polkit/50-jeeta-phone.rules → /etc/polkit-1/rules.d/50-jeeta-phone.rules (contracts §6.5(i)).
// User jeeta-phone may `systemctl restart` exactly jeeta-adb.service and jeeta-appium.service (recovery ladder,
// spec §9.5 L3); nothing else.
polkit.addRule(function (action, subject) {
  if (action.id !== 'org.freedesktop.systemd1.manage-units' || subject.user !== 'jeeta-phone') return polkit.Result.NOT_HANDLED;
  var unit = action.lookup('unit');
  var verb = action.lookup('verb');
  if ((unit === 'jeeta-adb.service' || unit === 'jeeta-appium.service') && verb === 'restart') return polkit.Result.YES;
  return polkit.Result.NOT_HANDLED;
});
```

`v2/deploy/host/udev/51-jeeta-phone.rules`:

```text
# v2/deploy/host/udev/51-jeeta-phone.rules → /etc/udev/rules.d/51-jeeta-phone.rules (contracts §6.5(i)).
# The phone's USB device (Google Pixel, idVendor 18d1 — check with `lsusb` and change it for another make):
# device node for the adb server's user, USB autosuspend off (a suspended port drops adb), and the sysfs
# `authorized` attribute group-writable by jeeta-phone (recovery rung USB_REAUTHORIZE, plan 14).
ACTION=="add|change", SUBSYSTEM=="usb", ENV{DEVTYPE}=="usb_device", ATTR{idVendor}=="18d1", GROUP="jeeta-phone", MODE="0660", TEST=="power/control", ATTR{power/control}="on", RUN+="/bin/chgrp jeeta-phone /sys%p/authorized", RUN+="/bin/chmod g+w /sys%p/authorized"
```

`v2/deploy/host/nftables/jeeta-phone.nft`:

```text
#!/usr/sbin/nft -f
# v2/deploy/host/nftables/jeeta-phone.nft → /etc/nftables.d/jeeta-phone.nft, loaded by jeeta-phone-firewall.service.
# Spec §10.5: adb (5037) and Appium (4723) are unauthenticated sockets that drive the phone; only user jeeta-phone
# may connect to them. The first two lines make a re-load replace the table instead of appending to it.
table inet jeeta_phone
delete table inet jeeta_phone
table inet jeeta_phone {
  chain output {
    type filter hook output priority 0; policy accept;
    oifname "lo" tcp dport { 5037, 4723 } meta skuid != "jeeta-phone" reject with tcp reset
  }
}
```

`v2/deploy/host/bin/jeeta-phone`:

```sh
#!/bin/sh
# v2/deploy/host/bin/jeeta-phone → /usr/local/bin/jeeta-phone (contracts §6.5(i) CLI). Run it as the service user:
#   sudo -u jeeta-phone jeeta-phone doctor [--fix] [--no-ask]
#   sudo -u jeeta-phone jeeta-phone migrate up|down [--steps N]|status
# JEETA_PHONE_RELEASE_DIR selects a release other than the active one (install-phone-release.sh migrates a new
# release before it switches `current`).
set -eu
set -a
. /etc/jeeta/phone/phone.env
set +a
export HOME=/var/lib/jeeta-phone/home
exec /opt/jeeta-phone/node/bin/node "${JEETA_PHONE_RELEASE_DIR:-/opt/jeeta-phone/current}/dist/composition/cli.js" "$@"
```

Make the wrapper executable: `chmod 0755 v2/deploy/host/bin/jeeta-phone`.

- [ ] **Step 4: Run it and see it pass; prove the firewall rule**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs test/deploy/host-files.spec.ts`
Expected: `Tests: 12 passed, 12 total`.

The nftables rule in a throwaway container (it loads twice without duplicating and lets only `jeeta-phone` reach
5037), run from `v2/`:

```bash
cat > /tmp/phone-nft-check.sh <<'EOF2'
set -e
apt-get update -qq && apt-get install -y -qq --no-install-recommends nftables >/dev/null
useradd --system --user-group jeeta-phone
nft -f /rule.nft && nft -f /rule.nft
echo "reject rules: $(nft list table inet jeeta_phone | grep -c 'reject with tcp reset')"
node -e "require('net').createServer(s=>s.end('ok')).listen(5037,'127.0.0.1')" &
sleep 1
probe='const s=require("net").connect(5037,"127.0.0.1");s.on("data",()=>{console.log("connected");process.exit(0)});s.on("error",e=>{console.log("refused:",e.code);process.exit(0)})'
echo "jeeta-phone: $(su -s /bin/sh jeeta-phone -c "node -e '$probe'")"
echo "nobody: $(su -s /bin/sh nobody -c "node -e '$probe'")"
echo "root: $(node -e "$probe")"
EOF2
docker run --rm --label jeeta-v2-05=1 --cap-add NET_ADMIN -v "$PWD/deploy/host/nftables/jeeta-phone.nft:/rule.nft:ro" \
  -v /tmp/phone-nft-check.sh:/check.sh:ro node:24.21.0-bookworm-slim bash /check.sh 2>&1 | tail -4
```

Expected:

```text
reject rules: 1
jeeta-phone: connected
nobody: refused: ECONNREFUSED
root: refused: ECONNREFUSED
```

What only the machine can prove (owner, runbook §8): `systemd-analyze verify /etc/systemd/system/jeeta-*.service`
prints nothing; `udevadm verify /etc/udev/rules.d/51-jeeta-phone.rules` succeeds once the `jeeta-phone` group exists;
the units run under `ProtectSystem=strict` without a `Read-only file system` error; `systemctl restart
jeeta-adb.service` as `jeeta-phone` succeeds through polkit while `systemctl restart ssh.service` is refused.

- [ ] **Step 5: Commit**

```bash
git add v2/deploy/systemd v2/deploy/host/polkit v2/deploy/host/udev v2/deploy/host/nftables v2/deploy/host/bin \
  v2/services/phone/test/deploy/host-files.spec.ts && git commit -m "feat(v2-phone): add the sandboxed host units, polkit, udev and firewall rules"
```

### Task 20: Host install, removal and release scripts

**Files:**
- Create: `v2/deploy/host/phone/install-phone-host.sh`, `v2/deploy/host/phone/uninstall-phone-host.sh`, `v2/deploy/host/phone/install-phone-release.sh`, `v2/deploy/host/phone/host-files.txt`
- Create: `v2/deploy/host/phone/appium/package.json`, `v2/deploy/host/phone/appium/package-lock.json` (generated in Step 3)
- Test: `v2/services/phone/test/deploy/install-scripts.spec.ts`

**Interfaces:**
- Consumes: the files of Task 19; `v2/deploy/env/phone.env.example` (Task 1); the release built by `pnpm --filter @jeeta/phone --prod deploy <dir>` (the spike's proven `pnpm deploy`, contracts §11 b.11).
- Produces: `install-phone-host.sh --platform-tools-zip <zip> --platform-tools-sha1 <sha1>` (re-runnable; last line `install-phone-host: OK (node v24.21.0, platform-tools 37.0.1, appium 3.8.0, uiautomator2 8.7.0)`), `uninstall-phone-host.sh [--purge]`, `install-phone-release.sh <out-dir> <version>`; the host layout of contracts §6.5(i) with C12.

Reversible like a migration: the install and the uninstall walk the same manifest (`host-files.txt`), so the
uninstall removes exactly what the install placed; it keeps operator data (`/etc/jeeta/phone`, the adb key,
evidence, experiment captures, the user) unless `--purge`. Every download is verified: Node against
`SHASUMS256.txt`, platform-tools against the SHA-1 of Google's index (the owner reads it, runbook §2), Appium through
the integrity hashes of the committed lock file (`npm ci`); each pinned version is checked after installing it
(C17). `nftables.service` is never touched (C13). The release script is the M1 stand-in for plan 10's `update.sh`
(same layout: `releases/<version>`, `current`, previous kept).

- [ ] **Step 1: Write the failing test**

`v2/services/phone/test/deploy/install-scripts.spec.ts`:

```ts
// v2/services/phone/test/deploy/install-scripts.spec.ts
import { existsSync, readFileSync } from 'node:fs';
import { join } from 'node:path';

const V2 = join(__dirname, '..', '..', '..', '..');
const read = (p: string): string => readFileSync(join(V2, 'deploy', p), 'utf8');

describe('host install scripts (runbook docs/v2/runbooks/phone-setup.md)', () => {
  const manifest = read('host/phone/host-files.txt').split('\n').filter((l) => l !== '' && !l.startsWith('#')).map((l) => l.split(' '));
  it('every manifest row names an existing source and a destination under the allowed host paths', () => {
    expect(manifest.length).toBe(8);
    for (const [mode, owner, src, dest] of manifest) {
      expect(mode).toMatch(/^0(644|755)$/);
      expect(owner).toBe('root:root');
      expect(existsSync(join(V2, src ?? ''))).toBe(true);
      expect(dest).toMatch(/^\/(etc\/systemd\/system|etc\/polkit-1\/rules\.d|etc\/udev\/rules\.d|etc\/nftables\.d|usr\/local\/bin)\//);
    }
  });
  it('install and uninstall both walk the same manifest, so the uninstall removes exactly what the install put there', () => {
    expect(read('host/phone/install-phone-host.sh')).toContain('done < "$V2_DIR/deploy/host/phone/host-files.txt"');
    expect(read('host/phone/uninstall-phone-host.sh')).toContain('done < "$V2_DIR/deploy/host/phone/host-files.txt"');
  });
  it('pins the proven versions and verifies every download', () => {
    const s = read('host/phone/install-phone-host.sh');
    expect(s).toContain('readonly NODE_VERSION=24.21.0');
    expect(s).toContain('readonly PLATFORM_TOOLS_VERSION=37.0.1');
    expect(s).toContain('readonly APPIUM_VERSION=3.8.0');
    expect(s).toContain('readonly UIAUTOMATOR2_DRIVER_VERSION=8.7.0');
    expect(s).toContain('sha256sum -c -');
    expect(s).toContain('sha1sum -c -');
    expect(s).toContain('npm ci --omit=dev');
    const appium = JSON.parse(read('host/phone/appium/package.json')) as { dependencies: Record<string, string> };
    expect(appium.dependencies).toEqual({ appium: '3.8.0' });
    const lock = JSON.parse(read('host/phone/appium/package-lock.json')) as { packages: Record<string, { version?: string; integrity?: string }> };
    expect(lock.packages['node_modules/appium']?.version).toBe('3.8.0');
    expect(lock.packages['node_modules/appium']?.integrity).toMatch(/^sha512-/);
  });
  it('the uninstall keeps operator data unless --purge', () => {
    const s = read('host/phone/uninstall-phone-host.sh');
    const purgeAt = s.indexOf('if [ "$PURGE" -eq 1 ]; then');
    expect(purgeAt).toBeGreaterThan(0);
    expect(s.indexOf('rm -rf /etc/jeeta/phone /var/lib/jeeta-phone')).toBeGreaterThan(purgeAt);
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs test/deploy/install-scripts.spec.ts`
Expected: FAIL with `ENOENT: no such file or directory, open` … `deploy/host/phone/host-files.txt`.

- [ ] **Step 3: Implement**

`v2/deploy/host/phone/host-files.txt`:

```text
# v2/deploy/host/phone/host-files.txt — every file install-phone-host.sh installs and uninstall-phone-host.sh removes.
# Columns: mode owner:group source (relative to v2/) destination
0644 root:root deploy/systemd/jeeta-phone-firewall.service /etc/systemd/system/jeeta-phone-firewall.service
0644 root:root deploy/systemd/jeeta-adb.service /etc/systemd/system/jeeta-adb.service
0644 root:root deploy/systemd/jeeta-appium.service /etc/systemd/system/jeeta-appium.service
0644 root:root deploy/systemd/jeeta-phone.service /etc/systemd/system/jeeta-phone.service
0644 root:root deploy/host/polkit/50-jeeta-phone.rules /etc/polkit-1/rules.d/50-jeeta-phone.rules
0644 root:root deploy/host/udev/51-jeeta-phone.rules /etc/udev/rules.d/51-jeeta-phone.rules
0644 root:root deploy/host/nftables/jeeta-phone.nft /etc/nftables.d/jeeta-phone.nft
0755 root:root deploy/host/bin/jeeta-phone /usr/local/bin/jeeta-phone
```

`v2/deploy/host/phone/appium/package.json`:

```json
{
  "name": "jeeta-phone-appium",
  "version": "0.0.0",
  "private": true,
  "description": "Pinned Appium for the phone host (contracts §6.5(i)); installed read-only into /opt/jeeta-phone/appium with npm ci.",
  "dependencies": {
    "appium": "3.8.0"
  }
}
```

Generate the lock file with the pinned Node's npm (Node 24.21.0), from `v2/deploy/host/phone/appium/`:

```bash
npm install --package-lock-only --ignore-scripts --no-audit --no-fund
node -p "const l=require('./package-lock.json'); [l.lockfileVersion, l.packages['node_modules/appium'].version, l.packages['node_modules/appium'].integrity.slice(0,7)].join(' ')"
```

Expected: `3 3.8.0 sha512-`. Commit the generated `package-lock.json` unchanged.

`v2/deploy/host/phone/install-phone-host.sh`:

```bash
#!/usr/bin/env bash
# v2/deploy/host/phone/install-phone-host.sh — host set-up of the phone stack (contracts §6.5(i), spec §10.5, §12.1).
# Run as root from a checkout (runbook docs/v2/runbooks/phone-setup.md, step 2):
#   sudo deploy/host/phone/install-phone-host.sh --platform-tools-zip <zip> --platform-tools-sha1 <sha1>
# Re-runnable: every step checks before it changes anything. Reverted by uninstall-phone-host.sh.
set -euo pipefail

readonly NODE_VERSION=24.21.0
readonly PLATFORM_TOOLS_VERSION=37.0.1
readonly APPIUM_VERSION=3.8.0
readonly UIAUTOMATOR2_DRIVER_VERSION=8.7.0
readonly USER_NAME=jeeta-phone
readonly OPT=/opt/jeeta-phone
readonly VAR=/var/lib/jeeta-phone
readonly ETC=/etc/jeeta/phone
V2_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)"
readonly V2_DIR
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT
CHANGED=0

die() { echo "install-phone-host: $*" >&2; exit 1; }
step() { echo "== $*"; }
as_user() { runuser -u "$USER_NAME" -- env HOME="$VAR/home" PATH="$OPT/node/bin:/usr/bin:/bin" "$@"; }

PT_ZIP=""
PT_SHA1=""
while [ $# -gt 0 ]; do
  case "$1" in
    --platform-tools-zip) PT_ZIP="${2:-}"; shift 2 ;;
    --platform-tools-sha1) PT_SHA1="${2:-}"; shift 2 ;;
    *) die "unknown argument: $1" ;;
  esac
done
[ "$(id -u)" -eq 0 ] || die "run as root (sudo)"
for b in curl sha1sum sha256sum tar unzip install getent useradd runuser systemctl udevadm nft; do
  command -v "$b" >/dev/null || die "missing command: $b"
done
[ -d /etc/polkit-1/rules.d ] || die "polkit with JavaScript rules is required (/etc/polkit-1/rules.d is missing)"
[ -d /etc/udev/rules.d ] || die "udev is required (/etc/udev/rules.d is missing)"
[ -f "$V2_DIR/deploy/host/phone/host-files.txt" ] || die "run from a v2 checkout ($V2_DIR has no deploy/host/phone/host-files.txt)"

step "user $USER_NAME"
if ! getent passwd "$USER_NAME" >/dev/null; then
  useradd --system --user-group --home-dir "$VAR/home" --no-create-home --shell /usr/sbin/nologin "$USER_NAME"
fi

step "directories"
install -d -o root -g root -m 0755 "$OPT" "$OPT/releases" "$OPT/android-sdk" "$VAR" "$VAR/state" /etc/jeeta
install -d -o root -g "$USER_NAME" -m 0750 "$ETC"
install -d -o "$USER_NAME" -g "$USER_NAME" -m 0700 "$ETC/secrets" "$VAR/home" "$VAR/home/.android" "$VAR/evidence" \
  "$VAR/experiments" "$VAR/state/appium"
[ -d /etc/nftables.d ] || install -d -o root -g root -m 0755 /etc/nftables.d

step "Node $NODE_VERSION"
if [ "$("$OPT/node/bin/node" --version 2>/dev/null || true)" != "v$NODE_VERSION" ]; then
  (
    cd "$TMP"
    curl -fsSLO "https://nodejs.org/dist/v$NODE_VERSION/node-v$NODE_VERSION-linux-x64.tar.xz"
    curl -fsSL "https://nodejs.org/dist/v$NODE_VERSION/SHASUMS256.txt" | grep " node-v$NODE_VERSION-linux-x64.tar.xz\$" | sha256sum -c -
  )
  rm -rf "$OPT/node.new"
  install -d -o root -g root -m 0755 "$OPT/node.new"
  tar -xJf "$TMP/node-v$NODE_VERSION-linux-x64.tar.xz" -C "$OPT/node.new" --strip-components=1 --no-same-owner
  rm -rf "$OPT/node"
  mv "$OPT/node.new" "$OPT/node"
  CHANGED=1
fi
[ "$("$OPT/node/bin/node" --version)" = "v$NODE_VERSION" ] || die "node is not v$NODE_VERSION"

step "platform-tools $PLATFORM_TOOLS_VERSION"
adb_version() { "$OPT/android-sdk/platform-tools/adb" version 2>/dev/null | sed -n 's/^Version \([0-9.]*\)-.*/\1/p'; }
if [ "$(adb_version || true)" != "$PLATFORM_TOOLS_VERSION" ]; then
  [ -n "$PT_ZIP" ] && [ -n "$PT_SHA1" ] || die "platform-tools $PLATFORM_TOOLS_VERSION is not installed: pass --platform-tools-zip and --platform-tools-sha1 (runbook step 2)"
  echo "$PT_SHA1  $PT_ZIP" | sha1sum -c - || die "platform-tools checksum mismatch"
  unzip -q "$PT_ZIP" -d "$TMP/pt"
  rm -rf "$OPT/android-sdk/platform-tools"
  mv "$TMP/pt/platform-tools" "$OPT/android-sdk/platform-tools"
  chown -R root:root "$OPT/android-sdk/platform-tools"
  chmod -R u=rwX,go=rX "$OPT/android-sdk/platform-tools"
  CHANGED=1
fi
[ "$(adb_version)" = "$PLATFORM_TOOLS_VERSION" ] || die "adb is not $PLATFORM_TOOLS_VERSION"

step "Appium $APPIUM_VERSION (read-only in $OPT/appium)"
install -d -o root -g root -m 0755 "$OPT/appium"
install -o root -g root -m 0644 "$V2_DIR/deploy/host/phone/appium/package.json" "$V2_DIR/deploy/host/phone/appium/package-lock.json" "$OPT/appium/"
appium_version() { "$OPT/node/bin/node" -p "require('$OPT/appium/node_modules/appium/package.json').version" 2>/dev/null; }
if [ "$(appium_version || true)" != "$APPIUM_VERSION" ]; then
  (cd "$OPT/appium" && PATH="$OPT/node/bin:$PATH" npm ci --omit=dev --no-audit --no-fund)
  CHANGED=1
fi
[ "$(appium_version)" = "$APPIUM_VERSION" ] || die "appium is not $APPIUM_VERSION"

step "uiautomator2 driver $UIAUTOMATOR2_DRIVER_VERSION (APPIUM_HOME $VAR/state/appium, installed as $USER_NAME)"
readonly DRIVER_PKG="$VAR/state/appium/node_modules/appium-uiautomator2-driver/package.json"
driver_version() { as_user node -p "require('$DRIVER_PKG').version" 2>/dev/null; }
if [ "$(driver_version || true)" != "$UIAUTOMATOR2_DRIVER_VERSION" ]; then
  if [ -f "$DRIVER_PKG" ]; then
    as_user env APPIUM_HOME="$VAR/state/appium" node "$OPT/appium/node_modules/appium/index.js" driver uninstall uiautomator2
  fi
  as_user env APPIUM_HOME="$VAR/state/appium" node "$OPT/appium/node_modules/appium/index.js" driver install "uiautomator2@$UIAUTOMATOR2_DRIVER_VERSION"
  CHANGED=1
fi
[ "$(driver_version)" = "$UIAUTOMATOR2_DRIVER_VERSION" ] || die "uiautomator2 driver is not $UIAUTOMATOR2_DRIVER_VERSION"

step "adb key (part of the secret package, spec §10.2)"
if [ ! -f "$VAR/home/.android/adbkey" ]; then
  as_user "$OPT/android-sdk/platform-tools/adb" keygen "$VAR/home/.android/adbkey"
fi
chown "$USER_NAME:$USER_NAME" "$VAR/home/.android/adbkey" "$VAR/home/.android/adbkey.pub"
chmod 0400 "$VAR/home/.android/adbkey" "$VAR/home/.android/adbkey.pub"

step "units, host rules and CLI (deploy/host/phone/host-files.txt)"
while read -r mode owner src dest; do
  case "$mode" in '' | '#'*) continue ;; esac
  if ! cmp -s "$V2_DIR/$src" "$dest"; then CHANGED=1; fi
  install -o "${owner%%:*}" -g "${owner##*:}" -m "$mode" "$V2_DIR/$src" "$dest"
done < "$V2_DIR/deploy/host/phone/host-files.txt"
udevadm control --reload
udevadm trigger --subsystem-match=usb --action=change

step "configuration"
if [ ! -f "$ETC/phone.env" ]; then
  install -o root -g "$USER_NAME" -m 0640 "$V2_DIR/deploy/env/phone.env.example" "$ETC/phone.env"
  echo "   created $ETC/phone.env from deploy/env/phone.env.example: set TENANT_ID and SERVICE_INSTANCE (runbook step 3)"
fi

step "services"
systemctl daemon-reload
systemctl enable --now jeeta-phone-firewall.service jeeta-adb.service jeeta-appium.service
if [ "$CHANGED" -eq 1 ]; then
  systemctl restart jeeta-phone-firewall.service jeeta-adb.service jeeta-appium.service
fi
systemctl enable jeeta-phone.service
if [ -e "$OPT/current" ] && [ -s "$ETC/secrets/nats.nkey" ] && [ -s "$ETC/secrets/database-url" ] && [ -s "$ETC/secrets/secret-keys" ]; then
  systemctl restart jeeta-phone.service
else
  echo "   jeeta-phone.service is enabled but not started: install the secrets and a release first (runbook steps 4 and 5)"
fi
for u in jeeta-phone-firewall.service jeeta-adb.service jeeta-appium.service; do
  [ "$(systemctl is-active "$u")" = "active" ] || die "$u is not active (journalctl -u $u)"
done
echo "install-phone-host: OK (node v$NODE_VERSION, platform-tools $PLATFORM_TOOLS_VERSION, appium $APPIUM_VERSION, uiautomator2 $UIAUTOMATOR2_DRIVER_VERSION)"
```

`v2/deploy/host/phone/uninstall-phone-host.sh`:

```bash
#!/usr/bin/env bash
# v2/deploy/host/phone/uninstall-phone-host.sh — reverts install-phone-host.sh (runbook "Kaldırma").
#   sudo deploy/host/phone/uninstall-phone-host.sh            code, units and host rules only
#   sudo deploy/host/phone/uninstall-phone-host.sh --purge    also /etc/jeeta/phone (config, secrets),
#                                                             /var/lib/jeeta-phone (adb key, evidence, captures) and the user
# Re-runnable: a step whose target is already gone is a no-op.
set -euo pipefail

readonly USER_NAME=jeeta-phone
V2_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)"
readonly V2_DIR
die() { echo "uninstall-phone-host: $*" >&2; exit 1; }
step() { echo "== $*"; }

PURGE=0
case "${1:-}" in
  '') ;;
  --purge) PURGE=1 ;;
  *) die "unknown argument: $1" ;;
esac
[ "$(id -u)" -eq 0 ] || die "run as root (sudo)"

step "services"
for u in jeeta-phone.service jeeta-appium.service jeeta-adb.service jeeta-phone-firewall.service; do
  if systemctl list-unit-files "$u" --no-legend 2>/dev/null | grep -q "^$u"; then
    systemctl disable --now "$u"
  fi
done

step "units, host rules and CLI (deploy/host/phone/host-files.txt)"
while read -r mode _owner _src dest; do
  case "$mode" in '' | '#'*) continue ;; esac
  rm -f "$dest"
done < "$V2_DIR/deploy/host/phone/host-files.txt"
rmdir /etc/nftables.d 2>/dev/null || true
systemctl daemon-reload
udevadm control --reload
nft delete table inet jeeta_phone 2>/dev/null || true

step "code (/opt/jeeta-phone)"
rm -rf /opt/jeeta-phone

if [ "$PURGE" -eq 1 ]; then
  step "data, configuration and user (--purge)"
  rm -rf /etc/jeeta/phone /var/lib/jeeta-phone
  rmdir /etc/jeeta 2>/dev/null || true
  if getent passwd "$USER_NAME" >/dev/null; then userdel "$USER_NAME"; fi
  if getent group "$USER_NAME" >/dev/null; then groupdel "$USER_NAME"; fi
else
  echo "   kept /etc/jeeta/phone, /var/lib/jeeta-phone and user $USER_NAME (pass --purge to remove them)"
fi
echo "uninstall-phone-host: OK"
```

`v2/deploy/host/phone/install-phone-release.sh`:

```bash
#!/usr/bin/env bash
# v2/deploy/host/phone/install-phone-release.sh — installs a locally built phone release (M1; plan 10's update.sh
# replaces this with the CI image, same layout: /opt/jeeta-phone/releases/<version>/, `current`, previous kept).
# Build it first, from the v2 directory of the checkout:
#   pnpm install --frozen-lockfile && pnpm generate && pnpm build && pnpm --filter @jeeta/phone --prod deploy <out-dir>
# then:
#   sudo deploy/host/phone/install-phone-release.sh <out-dir> <version>
set -euo pipefail

readonly OPT=/opt/jeeta-phone
die() { echo "install-phone-release: $*" >&2; exit 1; }

SRC="${1:-}"
VERSION="${2:-}"
[ -n "$SRC" ] && [ -n "$VERSION" ] || die "usage: install-phone-release.sh <out-dir> <version>"
[[ "$VERSION" =~ ^[A-Za-z0-9._-]{1,64}$ ]] || die "version must match [A-Za-z0-9._-]{1,64}"
[ "$(id -u)" -eq 0 ] || die "run as root (sudo)"
[ -f "$SRC/dist/composition/main.js" ] && [ -f "$SRC/dist/composition/cli.js" ] && [ -d "$SRC/prisma/migrations" ] \
  || die "$SRC is not a phone release (pnpm --filter @jeeta/phone --prod deploy <out-dir>)"
[ -x /usr/local/bin/jeeta-phone ] || die "run install-phone-host.sh first"

REL="$OPT/releases/$VERSION"
PREV="$(readlink "$OPT/current" 2>/dev/null || true)"
if [ "$PREV" = "$REL" ]; then
  echo "install-phone-release: $VERSION is already active"
  exit 0
fi
if [ ! -d "$REL" ]; then
  rm -rf "$REL.tmp"
  cp -a "$SRC" "$REL.tmp"
  chown -R root:root "$REL.tmp"
  chmod -R u=rwX,go=rX "$REL.tmp"
  mv "$REL.tmp" "$REL"
fi

echo "== migrate up ($VERSION)"
runuser -u jeeta-phone -- /usr/bin/env JEETA_PHONE_RELEASE_DIR="$REL" /usr/local/bin/jeeta-phone migrate up

echo "== switch current → $VERSION"
ln -sfn "$REL" "$OPT/current.new"
mv -T "$OPT/current.new" "$OPT/current"
systemctl restart jeeta-phone.service
for _ in $(seq 1 60); do
  if curl -fsS -o /dev/null http://127.0.0.1:4130/health/live; then
    echo "install-phone-release: $VERSION active (previous: ${PREV:-none})"
    exit 0
  fi
  sleep 1
done
echo "install-phone-release: $VERSION did not answer /health/live within 60 s; switching back" >&2
if [ -n "$PREV" ]; then
  ln -sfn "$PREV" "$OPT/current.new"
  mv -T "$OPT/current.new" "$OPT/current"
  systemctl restart jeeta-phone.service
fi
echo "the migrations of $VERSION are still applied; revert them with:" >&2
echo "  sudo -u jeeta-phone env JEETA_PHONE_RELEASE_DIR=$REL jeeta-phone migrate down --steps <number of new migrations>" >&2
exit 1
```

Make them executable: `chmod 0755 v2/deploy/host/phone/*.sh`.

- [ ] **Step 4: Run it and see it pass; run the scripts in a throwaway container**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs test/deploy/install-scripts.spec.ts && bash -n deploy/host/phone/install-phone-host.sh && bash -n deploy/host/phone/uninstall-phone-host.sh && bash -n deploy/host/phone/install-phone-release.sh`
Expected: `Tests: 4 passed, 4 total`; the three syntax checks print nothing.

The install → install again → uninstall → uninstall → purge cycle, in a Debian container whose `systemctl`, `udevadm`
and `nft` are recording stubs (only the machine has real ones), run from `v2/`:

```bash
curl -fsSLo /tmp/platform-tools_r37.0.1-linux.zip https://dl.google.com/android/repository/platform-tools_r37.0.1-linux.zip
SHA1=$(sha1sum /tmp/platform-tools_r37.0.1-linux.zip | cut -d' ' -f1)
cat > /tmp/phone-host-check.sh <<'EOF2'
set -e
apt-get update -qq && apt-get install -y -qq --no-install-recommends curl unzip xz-utils ca-certificates polkitd >/dev/null
mkdir -p /stubs /etc/udev/rules.d
for c in systemctl udevadm nft; do
  printf '#!/bin/sh\necho "%s $*" >> /calls.log\n[ "%s $1" = "systemctl is-active" ] && echo active\n[ "%s $1" = "systemctl list-unit-files" ] && echo "$2 enabled"\nexit 0\n' "$c" "$c" "$c" > /stubs/$c
  chmod +x /stubs/$c
done
export PATH=/stubs:$PATH
cp -r /src /work && cd /work
bash deploy/host/phone/install-phone-host.sh --platform-tools-zip /pt.zip --platform-tools-sha1 "$SHA1" | tail -1
: > /calls.log; bash deploy/host/phone/install-phone-host.sh | tail -1; echo "restarts on re-run: $(grep -c restart /calls.log || true)"
stat -c '%a %U %n' /var/lib/jeeta-phone/home/.android/adbkey /etc/jeeta/phone/phone.env /etc/jeeta/phone/secrets
bash deploy/host/phone/uninstall-phone-host.sh | tail -1; bash deploy/host/phone/uninstall-phone-host.sh | tail -1
ls -d /opt/jeeta-phone /etc/systemd/system/jeeta-adb.service 2>&1 | grep -c 'No such file'
bash deploy/host/phone/uninstall-phone-host.sh --purge | tail -1; getent passwd jeeta-phone || echo "user removed"
EOF2
docker run --rm --label jeeta-v2-05=1 -e SHA1="$SHA1" -v "$PWD:/src:ro" -v /tmp/platform-tools_r37.0.1-linux.zip:/pt.zip:ro \
  -v /tmp/phone-host-check.sh:/check.sh:ro node:24.21.0-bookworm-slim bash /check.sh
```

Expected, after the driver installer's and `adb keygen`'s own messages on stderr (behind a TLS-inspecting proxy add `-v /etc/ssl/certs/ca-certificates.crt:/extra-ca.crt:ro -e NODE_EXTRA_CA_CERTS=/extra-ca.crt -e CURL_CA_BUNDLE=/extra-ca.crt` to `docker run`):

```text
install-phone-host: OK (node v24.21.0, platform-tools 37.0.1, appium 3.8.0, uiautomator2 8.7.0)
install-phone-host: OK (node v24.21.0, platform-tools 37.0.1, appium 3.8.0, uiautomator2 8.7.0)
restarts on re-run: 0
400 jeeta-phone /var/lib/jeeta-phone/home/.android/adbkey
640 root /etc/jeeta/phone/phone.env
700 jeeta-phone /etc/jeeta/phone/secrets
uninstall-phone-host: OK
uninstall-phone-host: OK
2
uninstall-phone-host: OK
user removed
```

`install-phone-release.sh` needs a real `jeeta-phone` service and is exercised by the owner in runbook §5.

- [ ] **Step 5: Commit**

```bash
git add v2/deploy/host/phone v2/services/phone/test/deploy/install-scripts.spec.ts \
  && git commit -m "feat(v2-phone): install, release and remove the phone host stack with verified pinned downloads"
```

### Task 21: The phone set-up runbook

**Files:**
- Create: `v2/docs/runbooks/phone-setup.md`
- Test: `v2/services/phone/test/deploy/runbook.spec.ts`

**Interfaces:**
- Consumes: `ADB_DOCTOR_CHECKS`, `ATTESTED_CHECK_IDS` (Task 7); the scripts of Task 20; the console's Meta risk acceptance (plan 04, Kurulum > Meta riski); plan 01b's NATS key generation (the seed file of user `phone`) and Postgres bootstrap (role `v2_phone`).
- Produces: `v2/docs/runbooks/phone-setup.md` (spec §12.8 "telefon kurulumu"), sections 0–9 and "Removal", cited by Tasks 19, 20, 22–26.

The one-time phone set-up of spec §12.3 in its order, each step naming the `doctor` item that checks it (so a missed
step shows as drift or as a due attestation, never as a silent gap); the host install; configuration and secrets
(0400 files, spec §10.2); the release; `doctor`; the risk acceptance; the owner's manual M1 checks (USB pull red within
3 s / 6 s, adb server kill and restart, sandbox, firewall, localhost-only adb); running the experiments as
`jeeta-phone` and deleting their raw captures.

- [ ] **Step 1: Write the failing test**

`v2/services/phone/test/deploy/runbook.spec.ts`:

```ts
// v2/services/phone/test/deploy/runbook.spec.ts
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { ADB_DOCTOR_CHECKS, ATTESTED_CHECK_IDS } from '../../src/domain/doctor/doctor-checks';

const V2 = join(__dirname, '..', '..', '..', '..');
const runbook = readFileSync(join(V2, 'docs', 'runbooks', 'phone-setup.md'), 'utf8');

describe('phone set-up runbook (spec §12.3, §12.8)', () => {
  it('names every doctor item, so each set-up step is checked by doctor or attested', () => {
    const ids = [...ADB_DOCTOR_CHECKS.map((c) => c.id), ...ATTESTED_CHECK_IDS];
    expect(ids.filter((id) => !runbook.includes(`\`${id}\``))).toEqual([]);
  });
  it('uses the shipped scripts, the pinned platform-tools and the jeeta-phone user for every adb call', () => {
    for (const script of ['install-phone-host.sh', 'install-phone-release.sh', 'uninstall-phone-host.sh']) expect(runbook).toContain(script);
    expect(runbook).toContain('platform-tools_r37.0.1-linux.zip');
    const adbLines = runbook.split('\n').filter((l) => /platform-tools\/adb /.test(l));
    expect(adbLines.length).toBeGreaterThan(0);
    for (const l of adbLines) expect(l).toMatch(/sudo -u jeeta-phone .*adb -L tcp:127\.0\.0\.1:5037 /);
  });
  it('holds no phone number, e-mail address or secret value (spec §10.6)', () => {
    expect(runbook).not.toMatch(/\+\d{6,}|\b0\d{3} ?\d{3} ?\d{2} ?\d{2}\b|[A-Za-z0-9._%+-]+@[A-Za-z0-9-]+\.[A-Za-z]{2,}|SU[A-Z2-7]{40,}/);
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs test/deploy/runbook.spec.ts`
Expected: FAIL with `ENOENT: no such file or directory, open` … `docs/runbooks/phone-setup.md`.

- [ ] **Step 3: Write the runbook**

`v2/docs/runbooks/phone-setup.md`:

````markdown
# Runbook: phone set-up (plan 05)

Spec §12.3 (one-time phone set-up), §12.1 and §10.5 (host units and hardening), §7.5 (risk gate, device
experiments); contracts §6.5(i). Everything below runs on the machine, over SSH, as an administrator with `sudo`.
`v2/` is a checkout of the repository on the machine.

Never paste a phone number, username, message, screenshot or UI dump from this runbook's steps into the repository,
an issue or a chat: the repository is public (spec §10.6).

## 0. Before you start

- The machine (Ubuntu Server LTS, spec §12.2) runs the v2 stack of plan 01b (Postgres on `127.0.0.1:5440`, NATS on
  `127.0.0.1:4222`) and the console of plan 04 (operator login with TOTP).
- The phone: Pixel 8a or newer (spec §12.2), its USB cable, and the two SIMs (business number, probe number).
- The USB vendor id of the phone: plug it in and run `lsusb`. A Google Pixel is `18d1`. For another make, change
  `ATTR{idVendor}=="18d1"` in `v2/deploy/host/udev/51-jeeta-phone.rules` before step 2 (and commit that change).

## 1. The phone, once (spec §12.3, in this order)

Each line names the `jeeta-phone doctor` item that later checks it. "fix" = `doctor --fix` can correct it;
"attest" = adb cannot read it and `doctor` asks you (the answer is recorded with its date and asked again after 90
days).

1. Factory reset. Set up without a Google work account; sign in to one Play account only.
2. Settings > Security & privacy > Device unlock > Screen lock > **None** — `no-lock-screen`.
3. Settings > About phone > tap **Build number** seven times. Settings > System > Developer options > **USB
   debugging** on, and **Disable adb authorization timeout** on (the machine's key never expires:
   `adb_allowed_connection_time` = 0; the default drops it after 7 days) — `adb-auth-persistent` (fix).
4. Settings > System > Languages > **English (United States)** first — `locale-en`.
5. Settings > Battery > Battery health > Charging optimization > **Limit to 80%** — attest `charge-limit-80`.
6. Play Store > Settings > Network preferences > Auto-update apps > **Don't auto-update apps** — attest
   `play-auto-update-off`. Developer options > **Automatic system updates** off — `ota-auto-update-off` (fix).
7. Display > Screen timeout **1 minute** — `screen-timeout-60s` (fix). Developer options > **Stay awake** off —
   `stay-awake-off` (fix).
8. Developer options > Window / Transition / Animator duration scale **Animation off** — `animations-off` (fix).
9. From Play install **WhatsApp Business**, **WhatsApp**, **Instagram** and **Instagram Lite**; sign in: the
   business number in WhatsApp Business, the probe number in WhatsApp, the business account in Instagram, the probe
   account in Instagram Lite — `apps-installed`.
10. Notifications on for WhatsApp Business and Instagram; no business chat muted; Settings > Notifications >
    pop on screen (heads-up) off — `notifications-on`, `heads-up-off` (fix).
11. WhatsApp Business > Business tools: **Greeting message** and **Away message** off — attest
    `wa-business-auto-messages-off`.
12. ADBKeyboard (`com.android.adbkeyboard`): install its APK (step 4 shows the command), enable it, never make it the
    default keyboard — `adbkeyboard-ready` (fix enables it).
13. Security items of spec §10.5 — attest each: two-step verification PIN on **both** WhatsApp numbers
    (`wa-two-step-pin`); Instagram two-factor with an authenticator that is **not** on this phone
    (`ig-2fa-offdevice`); the operator's SIM-swap / number-port lock on both numbers (`sim-lock`); Find My Device on
    (`find-my-device`); the machine's disk LUKS-encrypted and unlocked by the TPM (`luks-tpm`).

Do not plug the phone into the machine yet if the host is not installed: the first USB connection must be answered
with the machine's own adb key (step 4).

## 2. Install the host stack

1. Download the pinned platform-tools zip and find its SHA-1 in Google's own index:
   ```bash
   cd /tmp
   curl -fsSLO https://dl.google.com/android/repository/platform-tools_r37.0.1-linux.zip
   curl -fsSL https://dl.google.com/android/repository/repository2-3.xml | grep -B3 'platform-tools_r37.0.1-linux.zip'
   ```
   The `<checksum type="sha1">` line printed just above the file name is the value for the next command.
2. Install (re-runnable; it never overwrites `/etc/jeeta/phone/phone.env` or a secret):
   ```bash
   cd ~/kds-marketing/v2
   sudo deploy/host/phone/install-phone-host.sh \
     --platform-tools-zip /tmp/platform-tools_r37.0.1-linux.zip --platform-tools-sha1 <the sha1 from step 1>
   ```
   Expected last line: `install-phone-host: OK (node v24.21.0, platform-tools 37.0.1, appium 3.8.0, uiautomator2 8.7.0)`.
   Behind a TLS-inspecting proxy add `NODE_EXTRA_CA_CERTS=/etc/ssl/certs/ca-certificates.crt` after `sudo`.

## 3. Configuration

`sudoedit /etc/jeeta/phone/phone.env`: set `TENANT_ID` to the deployment's tenant id (the same value every other v2
service has) and `SERVICE_INSTANCE` to the machine's name. Leave `PHONE_DEVICE_SERIAL` commented out while only one
phone is attached.

**Replacing the phone.** Without `PHONE_DEVICE_SERIAL` the service supervises the OLDEST device row it knows
(contracts C5): a new phone would be ignored while the old one stays `absent` (red). When you swap phones, set
`PHONE_DEVICE_SERIAL=<the new serial>` here (the serial `adb devices` prints in step 4) and
`sudo systemctl restart jeeta-phone`.

## 4. Secrets and the adb key

```bash
S=/etc/jeeta/phone/secrets
# the phone service's NATS seed, written for user "phone" by the NATS key generation of plan 01b:
sudo install -o jeeta-phone -g jeeta-phone -m 0400 <the phone seed file> $S/nats.nkey
# the database URL of role v2_phone (password from plan 01b's Postgres bootstrap):
printf 'postgresql://v2_phone:%s@127.0.0.1:5440/v2_phone' '<password>' | sudo install -o jeeta-phone -g jeeta-phone -m 0400 /dev/stdin $S/database-url
# the HMAC key ring of thread_tombstones (contracts D40): one fresh 32-byte key
printf 'k1:%s' "$(head -c 32 /dev/urandom | base64 -w0)" | sudo install -o jeeta-phone -g jeeta-phone -m 0400 /dev/stdin $S/secret-keys
```

The adb key `/var/lib/jeeta-phone/home/.android/adbkey` was created by step 2. Copy `adbkey` and the three secret
files into the offline secret package (spec §10.2).

Now plug the phone in. On the phone answer **"Allow USB debugging?"** with **Always allow from this computer**. Then:

```bash
sudo -u jeeta-phone /opt/jeeta-phone/android-sdk/platform-tools/adb -L tcp:127.0.0.1:5037 devices
```

Expected: one line `<serial>	device`. `unauthorized` means the dialog was not accepted. Install ADBKeyboard the same
way, as `jeeta-phone` (never as root: the firewall rule refuses every other user, root included):

```bash
sudo -u jeeta-phone /opt/jeeta-phone/android-sdk/platform-tools/adb -L tcp:127.0.0.1:5037 install <ADBKeyboard.apk>
```

## 5. Install a release and start the service

```bash
cd ~/kds-marketing/v2
pnpm install --frozen-lockfile && pnpm generate && pnpm build
pnpm --filter @jeeta/phone --prod deploy /tmp/jeeta-phone-release
sudo deploy/host/phone/install-phone-release.sh /tmp/jeeta-phone-release "$(git rev-parse --short HEAD)"
curl -fsS http://127.0.0.1:4130/health/ready
```

Expected: `install-phone-release: <version> active`, and a JSON body whose `checks` hold `phone.db` and
`phone.adb-server` with `"state":"up"` and `phone.control` with detail `NOT_ACCEPTED` (until step 7).

## 6. Doctor

```bash
sudo -u jeeta-phone jeeta-phone doctor
```

It prints one line per item (`OK`, `DRIFT`, `ATTEST <date>`, `DUE`, `ERROR`) and asks the attested questions. Exit 0 =
no drift, 1 = drift, 2 = no device or an item that could not be read. For fixable drift run `sudo -u jeeta-phone jeeta-phone doctor --fix`: it writes
device settings only while the device mode is `PAUSED` (a new device starts `PAUSED`; from plan 11 on, pause it in
the console first and resume afterwards). The same checks run every 15 minutes as the heartbeat check
`phone.device-settings`.

## 7. Meta risk acceptance

Experiments 2–6 touch the Meta apps and run only after the owner's written risk acceptance (spec §10.3): console >
Kurulum > Meta riski (plan 04). Within 5 s `phone.control` reports detail `ACCEPTED` on `/health/ready`.

## 8. Owner's manual checks for M1

1. **USB pull.** With the console's live board open, pull the USB cable. Within 3 s the monitor shows the phone
   red, within 6 s the console (spec B2). Plug it back: within 3 s `curl -fsS http://127.0.0.1:4130/health/ready`
   shows `phone.device:<id>` `up` again; the board turns green after 30 good samples in a row, about 30 s (spec §9.3:
   `down → up` needs 30 good samples).
2. **adb server restart.** `sudo systemctl kill -s SIGKILL jeeta-adb.service`. systemd starts it again after
   `RestartSec=2`; `phone.adb-server` turns `down` only if three consecutive 1 s samples fail (a fast restart may
   stay `up`), `phone.device` is `unknown` while the device tracker reconnects (back-off 1 s → 10 s),
   `systemdRestarts.adb` on the heartbeat grows by one within 10 s, and the device returns to `ready` without a human.
3. **Sandbox.** `systemctl show -p ProtectSystem,ProtectHome,NoNewPrivileges,User jeeta-adb jeeta-appium
   jeeta-phone` prints `strict`, `yes`, `yes`, `jeeta-phone` for each; `journalctl -u jeeta-adb -u jeeta-appium -u
   jeeta-phone -b` shows no `Read-only file system` error.
4. **Firewall.** `curl -s -o /dev/null -w '%{http_code}\n' http://127.0.0.1:4723/status` as your own user prints
   `000` (refused); `sudo -u jeeta-phone curl -s http://127.0.0.1:4723/status` prints Appium's JSON with
   `"ready":true`.
5. **adb on localhost only.** `ss -Hltn 'sport = :5037'` shows only `127.0.0.1` / `[::1]` addresses.
6. **State directories private.** `sudo stat -c '%a %U %n' /var/lib/jeeta-phone/state/adb /var/lib/jeeta-phone/state/appium
   /var/lib/jeeta-phone/state/phone /var/lib/jeeta-phone/evidence` prints `700 jeeta-phone` for each (the units'
   `StateDirectoryMode=0700`, spec §10.5; `/var/lib/jeeta-phone` itself stays root 0755 from the install script).

## 9. Device experiments (spec §7.5, experiments 1–6 and 9; spec §12.2 charge-limit check)

Throwaway scripts in `v2/experiments/phone/`, never part of the product. They run as `jeeta-phone` (the firewall lets
only that user reach adb and Appium), and `jeeta-phone` cannot read your checkout (home directories are 0750 on
Ubuntu): build them, deploy them to a world-readable directory, and run them from there:

```bash
cd ~/kds-marketing/v2 && pnpm --filter @jeeta/phone-experiments build
rm -rf /tmp/jeeta-phone-experiments && pnpm --filter @jeeta/phone-experiments --prod deploy /tmp/jeeta-phone-experiments
sudo -u jeeta-phone env EXP_SERIAL=<serial> PATH=/opt/jeeta-phone/node/bin:/usr/bin:/bin \
  node /tmp/jeeta-phone-experiments/dist/run.js exp1
```

Order: `exp1`; then (after step 7) `exp2` … `exp6`; then `cap` (72 h with the phone plugged in, the 80 % limit of
step 1.5 on; spec §12.2 "şarj sınırının tuttuğu 72 saatlik deneyle doğrulanır"); `exp9` last.

Experiments 2–6 refuse to start until step 7 is done. Experiments 2–6 also need, for that run only (typed into the
terminal, never written to a file):
`EXP_PROBE_WA_DIGITS`, `EXP_BUSINESS_WA_DIGITS`, `EXP_PROBE_IG_USERNAME`, `EXP_BUSINESS_IG_USERNAME`. Experiment 3
needs a second device (a laptop with WhatsApp Web and instagram.com) logged in as the PROBE accounts. Experiment 9
drains the battery to zero: run it last, with the phone unplugged, and allow a day.

Each run prints a block "paste under exp<n>": paste it into `docs/v2/device-experiments.md` under that experiment,
fill the decision table from its `D-…` lines, read the whole block once more for anything personal, then delete the
raw captures: `sudo rm -rf /var/lib/jeeta-phone/experiments/<exp>-<run id>/raw`.

## Removal

`sudo deploy/host/phone/uninstall-phone-host.sh` removes code, units, host rules and the CLI and keeps configuration,
secrets, the adb key, evidence and the user; `--purge` removes those too (the phone then needs a new USB
authorisation).
````

- [ ] **Step 4: Run it and see it pass**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs test/deploy/runbook.spec.ts`
Expected: `Tests: 3 passed, 3 total`.

- [ ] **Step 5: Commit**

```bash
git add v2/docs/runbooks/phone-setup.md v2/services/phone/test/deploy/runbook.spec.ts \
  && git commit -m "feat(v2-phone): add the phone set-up runbook"
```

### Task 22: The experiments package and its helpers (sanitiser, risk gate, report)

**Files:**
- Create: `v2/experiments/phone/package.json`, `v2/experiments/phone/tsconfig.json`, `v2/experiments/phone/tsconfig.build.json`, `v2/experiments/phone/jest.config.cjs`
- Create: `v2/experiments/phone/src/lib/device.ts`, `stats.ts`, `sanitize.ts`, `gate.ts`, `report.ts`, `prompt.ts`, `ui.ts`, `notif.ts`, `info.ts`, `appium.ts`, `channels.ts` (under `v2/experiments/phone/src/lib/`)
- Modify: `v2/pnpm-workspace.yaml`, `v2/tsconfig.json`, `v2/tsconfig.build.json`, `v2/tools/check-catalog.cjs`
- Test: `v2/experiments/phone/src/lib/stats.spec.ts`, `sanitize.spec.ts`, `gate.spec.ts`, `report.spec.ts`, `ui.spec.ts`

**Interfaces:**
- Consumes: `remote(options)` from `webdriverio` 9.32.0 (capabilities `platformName`, `appium:automationName` `UiAutomator2`, `appium:udid`, `appium:noReset`, `appium:systemPort`; `Session.$(selector)`, `.$$(selector).length`, `.setValue(text)`, `.getText()`, `.getPageSource()`, `.deleteSession()` — the calls proven against Appium 3.8.0 in this plan's research); the `phone.control` detail of `/health/ready` (Contract addition C11; `HealthReadyResponseSchema`, contracts §2); `jest.base.cjs` (plan 01a).
- Produces: package `@jeeta/phone-experiments` (scripts `build`, `test`, `exp`); `interface ExpEnv`, `expEnv()`, `execOut(env, args, opts?): Promise<ShellResult>`, `host(bin, args)`, `sleep(ms)`; `summarize(durations): Summary`; `shapeOf`, `RawRecord`, `splitRecords`, `recordPackage`, `sanitizeRecord`, `sanitizeDump(dump, tokens, exactPackage): string[][]`; `riskAccepted(healthUrl)`, `requireRiskAccepted(healthUrl)`; `Criterion`, `ExperimentReport`, `newRunId()`, `runDir(env, experiment, runId)`, `writeReport(dir, report)`, `toMarkdown(report)`; `Operator`, `consoleOperator()`; `UiNode`, `uiNodes(xml)`, `rawUiDump(env)`, `sanitizeNode(node, tokens)`; `NOTIFICATION_DUMP_MARKER`, `dumpFamily`, `keyOf`, `watchFor`, `snapshotRecords`, `field`; `deviceInfo`, `appVersions`, `foregroundPackage`; `Session`, `openSession(env)`; `ChannelPair`, `CHANNELS`, `META_PACKAGES`, `Identities`, `identitiesFromEnv()`.

Throwaway scripts, never product code (spec §7.5 "ürün koduna girmeyen, tek kullanımlık betikler"): not imported by
any service, not built into any image, allowed to read `process.env` and to use `child_process` and WebdriverIO
(Contract addition C16). They follow the product's adb rules anyway (raw argv, a command word first, the
`tcp:127.0.0.1` client socket, success markers). They run on the machine as `jeeta-phone` (runbook §9) and write raw
captures only under `/var/lib/jeeta-phone/experiments/<exp>-<run>/raw` (0700 / 0600), which the owner deletes after
review. The package is deployed with `pnpm --filter @jeeta/phone-experiments --prod deploy <dir>` (its `files` is
`dist`), because `jeeta-phone` cannot read the owner's checkout. The only output that may leave the machine is the
sanitised report: every value becomes its shape (upper-case letters `A`, other letters `a`, digits `N`, at most 120
characters) unless it carries the run's own token `JEETA-EXP<n>-<8 hex>` or is a short literal
(`true`, `false`, `null`, 1–3 digits). Experiments 2–6 refuse to start unless the phone service's `/health/ready`
reports `phone.control` with detail `ACCEPTED`. Identities (numbers, usernames) are typed into the terminal for one
run (`EXP_PROBE_WA_DIGITS`, `EXP_BUSINESS_WA_DIGITS`, `EXP_PROBE_IG_USERNAME`, `EXP_BUSINESS_IG_USERNAME`) and never
written to a file.

- [ ] **Step 1: Register the package and write the failing tests**

In `v2/pnpm-workspace.yaml` (plan 01a) add `  - experiments/*` to `packages` after `  - tools/*`; add to `catalog`,
after the `# test` group:

```yaml
  # device experiments of plan 05 only (never a service dependency)
  webdriverio: 9.32.0
```

and to `allowBuilds`:

```yaml
  edgedriver: false           # webdriverio's Edge driver downloader: never used against Appium
  geckodriver: false          # webdriverio's Firefox driver downloader: never used against Appium
```

In `v2/tools/check-catalog.cjs` (as plan 01b Task 13 leaves it, `const dirs = ['.', 'deploy/nats', ...['libs',
'services', 'tools', 'tests'].flatMap((d) =>`; contracts §11 b.12) append `'experiments'` to the inner list, giving
`['libs', 'services', 'tools', 'tests', 'experiments']`; leave the fixed entries before the spread (`'.'`,
`'deploy/nats'` and any that another plan added) unchanged.
In `v2/tsconfig.json` add `{ "path": "experiments/phone" }`; in `v2/tsconfig.build.json` add
`{ "path": "experiments/phone/tsconfig.build.json" }`.

`v2/experiments/phone/package.json`:

```json
{
  "name": "@jeeta/phone-experiments",
  "version": "0.0.0",
  "private": true,
  "description": "Throwaway device experiments of plan 05 (spec §7.5). Never imported by a service; never shipped.",
  "files": ["dist"],
  "scripts": {
    "build": "tsc -p tsconfig.build.json",
    "test": "jest --config jest.config.cjs",
    "exp": "node dist/run.js"
  },
  "dependencies": {
    "webdriverio": "catalog:"
  }
}
```

`v2/experiments/phone/tsconfig.json`:

```json
{
  "extends": "../../tsconfig.base.json",
  "compilerOptions": {
    "noEmit": true,
    "tsBuildInfoFile": "../../.tsbuild/phone-experiments.tsbuildinfo",
    "types": ["node", "jest"]
  },
  "include": ["src/**/*.ts"]
}
```

`v2/experiments/phone/tsconfig.build.json`:

```json
{
  "extends": "../../tsconfig.base.json",
  "compilerOptions": {
    "rootDir": "src",
    "outDir": "dist",
    "tsBuildInfoFile": "dist/.tsbuildinfo",
    "types": ["node"]
  },
  "include": ["src/**/*.ts"],
  "exclude": ["src/**/*.spec.ts"]
}
```

`v2/experiments/phone/jest.config.cjs`:

```js
/** Unit tests of the experiment helpers (sanitiser, statistics, gate, report). The experiments themselves need the phone. */
/** @type {import('jest').Config} */
module.exports = {
  ...require('../../jest.base.cjs'),
  displayName: 'phone-experiments',
  rootDir: __dirname,
  testMatch: ['<rootDir>/src/**/*.spec.ts'],
};
```

`v2/experiments/phone/src/lib/stats.spec.ts`:

```ts
// v2/experiments/phone/src/lib/stats.spec.ts
import { summarize } from './stats';

describe('summarize', () => {
  it('nearest-rank percentiles', () => {
    const d = Array.from({ length: 100 }, (_, i) => i + 1);
    expect(summarize(d)).toEqual({ n: 100, p50: 50, p95: 95, p99: 99, max: 100 });
    expect(summarize([])).toEqual({ n: 0, p50: 0, p95: 0, p99: 0, max: 0 });
  });
});
```

`v2/experiments/phone/src/lib/sanitize.spec.ts`:

```ts
// v2/experiments/phone/src/lib/sanitize.spec.ts
import { sanitizeDump, shapeOf, splitRecords } from './sanitize';

const TOKEN = 'JEETA-EXP2-01900000';
const DUMP = [
  "Current Notification Manager state (filtered to 'com.example'):",
  '  Notification List:',
  '    NotificationRecord(0x0a1b2c3d: pkg=com.example.business user=UserHandle{0} id=7 tag=Ab12 importance=4 key=0|com.example.business|7|Ab12|10123: Notification(channel=msgs))',
  '      uid=10123 userId=0',
  '      shortcut=Zz99xx@example.org found valid? true',
  '      extras={',
  '                android.title=String (Ayşe Kaya)',
  `                android.text=String (${TOKEN} merhaba 😀)`,
  '                android.isGroupConversation=Boolean (false)',
  '                android.messages=Bundle[] (1)',
  `                  [0] Bundle[{extras=Bundle[{}], sender_person=android.app.Person@1, sender=Ayşe Kaya, text=${TOKEN} merhaba 😀, time=1790975404161}]`,
  '      }',
  '    NotificationRecord(0x0e0e0e0e: pkg=com.example.business user=UserHandle{0} id=8 tag=Q9 importance=4 key=0|com.example.business|8|Q9|10123: Notification(channel=msgs))',
  '      extras={',
  '                android.text=String (a real customer message)',
  '      }',
  '    NotificationRecord(0x0f0f0f0f: pkg=com.example.probe user=UserHandle{0} id=9 tag=R1 importance=4 key=0|com.example.probe|9|R1|10124: Notification(channel=msgs))',
  `                android.text=String (${TOKEN} other app)`,
  '  ',
  '  mArchive=Archive (0 notifications)',
].join('\n');

describe('the experiments\' sanitiser (spec §10.6)', () => {
  it('shapes letters, digits, keeps punctuation and bounds the length', () => {
    expect(shapeOf('Ayşe +44 7700 900123')).toBe('Aaaa +NN NNNN NNNNNN');
    expect(shapeOf('x'.repeat(500))).toHaveLength(120);
  });
  it('splits records at their headers and ends them at a section line', () => {
    expect(splitRecords(DUMP).map((r) => r.lines.length)).toEqual([9, 3, 1]);
  });
  it('keeps only records of the exact package that carry our token; every other value becomes its shape', () => {
    const out = sanitizeDump(DUMP, [TOKEN], 'com.example.business');
    expect(out).toHaveLength(1);
    const text = (out[0] ?? []).join('\n');
    expect(text).toContain(`android.text=String (${TOKEN} merhaba 😀)`);
    expect(text).toContain('android.title=String (<Aaaa Aaaa>)');
    expect(text).toContain('sender=<Aaaa Aaaa>');
    expect(text).toContain(`text=${TOKEN} merhaba 😀`);
    expect(text).toContain('time=<NNNNNNNNNNNNN>');
    expect(text).toContain('android.isGroupConversation=Boolean (false)');
    expect(text).toContain('android.messages=Bundle[] (1)');
    expect(text).toContain('shortcut=<AaNNaa@aaaaaaa.aaa> found valid? true');
    expect(text).toMatch(/^header pkg=com\.example\.business user=UserHandle\{0\} id=7 tag=<AaNN>/);
    expect(text).not.toMatch(/Ayşe|Kaya|real customer|Zz99xx|1790975404161/);
  });
});
```

`v2/experiments/phone/src/lib/gate.spec.ts`:

```ts
// v2/experiments/phone/src/lib/gate.spec.ts
import { createServer, type Server } from 'node:http';
import { riskAccepted } from './gate';

function serve(status: number, body: unknown): Promise<{ server: Server; url: string }> {
  return new Promise((resolve) => {
    const server = createServer((_q, res) => { res.writeHead(status, { 'content-type': 'application/json' }); res.end(JSON.stringify(body)); });
    server.listen(0, '127.0.0.1', () => {
      const a = server.address();
      resolve({ server, url: `http://127.0.0.1:${typeof a === 'object' && a ? a.port : 0}/health/ready` });
    });
  });
}

describe('risk gate check of the experiments', () => {
  it('open only when phone.control says ACCEPTED, even on a 503 body', async () => {
    const yes = await serve(503, { status: 'not-ready', checks: [{ name: 'phone.db', detail: null }, { name: 'phone.control', detail: 'ACCEPTED' }] });
    expect(await riskAccepted(yes.url)).toBe(true);
    yes.server.close();
    const no = await serve(200, { status: 'ready', checks: [{ name: 'phone.control', detail: 'NOT_ACCEPTED' }] });
    expect(await riskAccepted(no.url)).toBe(false);
    no.server.close();
    expect(await riskAccepted('http://127.0.0.1:9/health/ready')).toBe(false);
  });
});
```

`v2/experiments/phone/src/lib/report.spec.ts`:

```ts
// v2/experiments/phone/src/lib/report.spec.ts
import { toMarkdown, type ExperimentReport } from './report';

const base: ExperimentReport = {
  experiment: 'exp1', runId: 'a1b2c3d4', startedAt: '2026-10-05T10:00:00.000Z', finishedAt: '2026-10-05T10:10:00.000Z',
  device: { model: 'Pixel 8a', androidVersion: '16', buildId: 'BP2A.0' }, apps: {},
  criteria: [{ name: 'p95', expected: '≤ 400 ms', observed: '61 ms', pass: true }], decisions: { 'D-NOTIF-POLL-1HZ': 'yes' }, notes: [], sanitized: {},
};

describe('toMarkdown', () => {
  it('PASS only when every criterion passed; FAIL when one failed; PARTIAL otherwise', () => {
    expect(toMarkdown(base)).toContain('Status: **PASS**');
    expect(toMarkdown({ ...base, criteria: [...base.criteria, { name: 'x', expected: 'y', observed: 'z', pass: false }] })).toContain('Status: **FAIL**');
    expect(toMarkdown({ ...base, criteria: [{ name: 'x', expected: 'y', observed: 'z', pass: null }] })).toContain('Status: **PARTIAL**');
  });
  it('writes the decision keys and escapes pipes', () => {
    const md = toMarkdown({ ...base, criteria: [{ name: 'a', expected: 'b', observed: 'c|d', pass: true }] });
    expect(md).toContain('- `D-NOTIF-POLL-1HZ`: `yes`');
    expect(md).toContain('c\\|d');
  });
});
```

`v2/experiments/phone/src/lib/ui.spec.ts`:

```ts
// v2/experiments/phone/src/lib/ui.spec.ts
import { sanitizeNode, uiNodes } from './ui';

const XML = '<?xml version="1.0"?><hierarchy rotation="0"><node index="0" text="JEETA-EXP4-x &amp; çğ 😀&#10;y" resource-id="com.example:id/entry" class="android.widget.EditText" package="com.example" content-desc="" enabled="true" focused="true" bounds="[0,1700][900,1800]" /><node text="Kişi Adı" resource-id="com.example:id/title" class="android.widget.TextView" package="com.example" content-desc="Profil" enabled="true" focused="false" bounds="[0,0][10,10]"/></hierarchy>';

describe('ui helpers', () => {
  it('decodes attributes, including entities and newlines', () => {
    const nodes = uiNodes(XML);
    expect(nodes[0]).toMatchObject({ cls: 'android.widget.EditText', text: 'JEETA-EXP4-x & çğ 😀\ny', resourceId: 'com.example:id/entry', focused: true });
    expect(nodes).toHaveLength(2);
  });
  it('sanitised nodes keep structure and our token only', () => {
    const [a, b] = uiNodes(XML);
    expect(a && sanitizeNode(a, ['JEETA-EXP4-x'])).toContain('text=JEETA-EXP4-x & çğ 😀');
    expect(b && sanitizeNode(b, ['JEETA-EXP4-x'])).toBe('android.widget.TextView id=com.example:id/title desc=<6 chars> text=<8 chars> enabled=true bounds=[0,0][10,10]');
  });
});
```

- [ ] **Step 2: Run them and see them fail**

Run from `v2/`: `pnpm install && pnpm --filter @jeeta/phone-experiments test`
Expected: `pnpm install` adds `webdriverio 9.32.0` without `ERR_PNPM_IGNORED_BUILDS`; the tests FAIL, five suites, with `Cannot find module './stats'`, `'./sanitize'`, `'./gate'`, `'./report'` and `'./ui'`.

- [ ] **Step 3: Implement**

`v2/experiments/phone/src/lib/device.ts`:

```ts
// v2/experiments/phone/src/lib/device.ts — throwaway device helper of the plan 05 experiments (not product code)
import { spawn } from 'node:child_process';

export interface ExpEnv { adbBin: string; adbPort: number; serial: string; outDir: string; appiumUrl: string; healthUrl: string }

/** Read once, here only (throwaway scripts; the product reads env in composition/config.ts). */
export function expEnv(): ExpEnv {
  const serial = process.env['EXP_SERIAL'];
  if (!serial) throw new Error('set EXP_SERIAL to the phone\'s adb serial (sudo -u jeeta-phone /opt/jeeta-phone/android-sdk/platform-tools/adb -L tcp:127.0.0.1:5037 devices)');
  return {
    adbBin: process.env['EXP_ADB_BIN'] ?? '/opt/jeeta-phone/android-sdk/platform-tools/adb',
    adbPort: Number(process.env['EXP_ADB_PORT'] ?? '5037'),
    serial,
    outDir: process.env['EXP_OUT_DIR'] ?? '/var/lib/jeeta-phone/experiments',
    appiumUrl: process.env['EXP_APPIUM_URL'] ?? 'http://127.0.0.1:4723',
    healthUrl: process.env['EXP_PHONE_HEALTH_URL'] ?? 'http://127.0.0.1:4130/health/ready',
  };
}

export interface ShellResult { ok: boolean; text: string; durationMs: number; error: string | null }

/** `adb -L tcp:127.0.0.1:<port> -s <serial> exec-out <argv…>`: the same rules as the product adapter (raw argv, the
 *  first argument a command word, a 127.0.0.1 client spec so no rival adb server is ever started, success = marker). */
export function execOut(env: ExpEnv, args: readonly string[], opts: { marker?: string | RegExp | null; timeoutMs?: number } = {}): Promise<ShellResult> {
  if (!/^[a-z][a-z0-9_.-]*$/.test(args[0] ?? '')) return Promise.resolve({ ok: false, text: '', durationMs: 0, error: 'first argument must be a command word' });
  const started = performance.now();
  return new Promise((resolve) => {
    const child = spawn(env.adbBin, ['-L', `tcp:127.0.0.1:${env.adbPort}`, '-s', env.serial, 'exec-out', ...args], { shell: false, stdio: ['ignore', 'pipe', 'pipe'] });
    const out: Buffer[] = [];
    let err = '';
    const timer = setTimeout(() => child.kill('SIGKILL'), opts.timeoutMs ?? 10_000);
    child.stdout.on('data', (c: Buffer) => out.push(c));
    child.stderr.on('data', (c: Buffer) => { err += c.toString('utf8'); });
    child.on('error', (e) => { clearTimeout(timer); resolve({ ok: false, text: '', durationMs: Math.round(performance.now() - started), error: e.message }); });
    child.on('close', () => {
      clearTimeout(timer);
      const text = Buffer.concat(out).toString('utf8');
      const marker = opts.marker ?? null;
      const ok = marker === null ? text.length > 0 : typeof marker === 'string' ? text.includes(marker) : marker.test(text);
      resolve({ ok, text, durationMs: Math.round(performance.now() - started), error: ok ? null : (err.trim() || 'marker missing') });
    });
  });
}

/** Host-side process (pgrep, ss) — the experiments may run host commands; the product may not outside its adapters. */
export function host(bin: string, args: readonly string[]): Promise<string> {
  return new Promise((resolve) => {
    const child = spawn(bin, [...args], { shell: false, stdio: ['ignore', 'pipe', 'ignore'] });
    const out: Buffer[] = [];
    child.stdout.on('data', (c: Buffer) => out.push(c));
    child.on('error', () => resolve(''));
    child.on('close', () => resolve(Buffer.concat(out).toString('utf8')));
  });
}

export const sleep = (ms: number): Promise<void> => new Promise((r) => setTimeout(r, ms));
```

`v2/experiments/phone/src/lib/stats.ts`:

```ts
// v2/experiments/phone/src/lib/stats.ts
export interface Summary { n: number; p50: number; p95: number; p99: number; max: number }

/** Nearest-rank percentiles of durations (ms). */
export function summarize(durations: readonly number[]): Summary {
  const s = [...durations].sort((a, b) => a - b);
  const at = (p: number): number => (s.length === 0 ? 0 : (s[Math.min(s.length - 1, Math.ceil((p / 100) * s.length) - 1)] ?? 0));
  return { n: s.length, p50: at(50), p95: at(95), p99: at(99), max: s.at(-1) ?? 0 };
}
```

`v2/experiments/phone/src/lib/sanitize.ts`:

```ts
// v2/experiments/phone/src/lib/sanitize.ts
// Spec §10.6 / §7.5 "Kanıt": no real notification, UI dump or message text may leave the machine. Everything the
// experiments write to docs/v2/device-experiments.md goes through here first.

/** "Ayşe Test +90 500 000 00 01" → "Aaaa Aaaa +NN NNN NNN NN NN": letters → a/A, digits → N, the rest kept. The shape tells
 *  plans 11–13 what a field looks like (a JID, a shortcut id, a timestamp) without its content. */
export function shapeOf(value: string): string {
  return [...value].map((ch) => (/\p{Lu}/u.test(ch) ? 'A' : /\p{L}/u.test(ch) ? 'a' : /\p{N}/u.test(ch) ? 'N' : ch)).join('').slice(0, 120);
}

/** One `NotificationRecord(…)` block of a `dumpsys notification --noredact` dump. */
export interface RawRecord { header: string; lines: string[] }

export function splitRecords(dump: string): RawRecord[] {
  const records: RawRecord[] = [];
  let current: RawRecord | null = null;
  for (const line of dump.split('\n')) {
    if (/^\s+NotificationRecord\(/.test(line)) {
      current = { header: line, lines: [] };
      records.push(current);
    } else if (current && /^ {5,}/.test(line)) {
      current.lines.push(line);               // record bodies are indented 6+ spaces; section lines 2
    } else {
      current = null;
    }
  }
  return records;
}

/** The package of a record header "NotificationRecord(0x…: pkg=<pkg> user=…". */
export function recordPackage(r: RawRecord): string | null {
  return /pkg=(\S+)/.exec(r.header)?.[1] ?? null;
}

/** A record reduced to what a plan may see: the key=value structure with every value shaped, except values that
 *  contain one of the experiment's own synthetic tokens (those were written by us and are kept verbatim). */
/** Booleans, null and small counts are structure, not content (no phone number has three digits or fewer). */
const LITERAL = /^(?:true|false|null|\d{1,3})$/;

export function sanitizeRecord(r: RawRecord, tokens: readonly string[]): string[] {
  const keep = (v: string): string => (tokens.some((t) => v.includes(t)) || LITERAL.test(v) ? v : `<${shapeOf(v)}>`);
  const out = [`header ${shapeHeader(r.header)}`];
  for (const line of r.lines) {
    const shortcut = /^(\s*)shortcut=(\S+) found valid\? (true|false)$/.exec(line);
    if (shortcut) { out.push(`${shortcut[1] ?? ''}shortcut=${keep(shortcut[2] ?? '')} found valid? ${shortcut[3] ?? ''}`); continue; }
    const kv = /^(\s*)([\w.[\]]+)=(.*)$/.exec(line);
    const extra = /^(\s*)(android\.[\w.]+)=(\w+(?:\[\])?) \((.*)\)$/.exec(line);
    const bundle = /^(\s*)\[(\d+)\] Bundle\[\{(.*)\}\]$/.exec(line);
    if (extra) out.push(`${extra[1] ?? ''}${extra[2] ?? ''}=${extra[3] ?? ''} (${keep(extra[4] ?? '')})`);
    else if (bundle) out.push(`${bundle[1] ?? ''}[${bundle[2] ?? ''}] Bundle{${(bundle[3] ?? '').split(', ').map((f) => { const i = f.indexOf('='); return i < 0 ? `<${shapeOf(f)}>` : `${f.slice(0, i)}=${keep(f.slice(i + 1))}`; }).join(', ')}}`);
    else if (kv) out.push(`${kv[1] ?? ''}${kv[2] ?? ''}=${keep(kv[3] ?? '')}`);
  }
  return out;
}

function shapeHeader(header: string): string {
  return header.trim().replace(/(tag|key)=(\S+)/g, (_m, k: string, v: string) => `${k}=<${shapeOf(v)}>`).replace(/^NotificationRecord\(0x[0-9a-f]+: /, '').slice(0, 200);
}

/** Only the records that carry one of our tokens leave the raw capture (a customer's notification never does). */
export function sanitizeDump(dump: string, tokens: readonly string[], exactPackage: string): string[][] {
  return splitRecords(dump)
    .filter((r) => recordPackage(r) === exactPackage && r.lines.some((l) => tokens.some((t) => l.includes(t))))
    .map((r) => sanitizeRecord(r, tokens));
}
```

`v2/experiments/phone/src/lib/gate.ts`:

```ts
// v2/experiments/phone/src/lib/gate.ts
/** Spec §7.5 / §10.3: experiments 2–6 touch the Meta apps and run only after the owner's written risk acceptance.
 *  The phone service already reads it (KV v2-control/metaRiskAccepted) and reports it as the detail of its
 *  phone.control check on /health/ready (Contract addition of plan 05: ACCEPTED | NOT_ACCEPTED | NOT_READ). */
export async function riskAccepted(healthUrl: string): Promise<boolean> {
  try {
    const res = await fetch(healthUrl, { signal: AbortSignal.timeout(3_000) });
    const body = (await res.json()) as { checks?: Array<{ name?: unknown; detail?: unknown }> };
    return body.checks?.some((c) => c.name === 'phone.control' && c.detail === 'ACCEPTED') ?? false;
  } catch {
    return false;
  }
}

export async function requireRiskAccepted(healthUrl: string): Promise<void> {
  if (!(await riskAccepted(healthUrl))) {
    throw new Error('the Meta risk acceptance is not recorded (or the phone service is not running): record it in the console, '
      + 'Kurulum > Meta riski, then run this experiment again (spec §10.3)');
  }
}
```

`v2/experiments/phone/src/lib/report.ts`:

```ts
// v2/experiments/phone/src/lib/report.ts
import { mkdir, writeFile } from 'node:fs/promises';
import { join } from 'node:path';
import type { ExpEnv } from './device';

export interface Criterion { name: string; expected: string; observed: string; pass: boolean | null }
export interface ExperimentReport {
  experiment: string;
  runId: string;
  startedAt: string;
  finishedAt: string;
  device: { model: string; androidVersion: string; buildId: string };
  apps: Record<string, string | null>;
  criteria: Criterion[];
  /** The decision keys of docs/v2/device-experiments.md this run settles (key → value). */
  decisions: Record<string, string>;
  notes: string[];
  /** Sanitised notification records / UI nodes (sanitize.ts): the only capture that may leave the machine. */
  sanitized: Record<string, string[][]>;
}

export const newRunId = (): string => Array.from(crypto.getRandomValues(new Uint8Array(4)), (b) => b.toString(16).padStart(2, '0')).join('');

/** Raw captures stay under <outDir>/<experiment>-<runId>/raw (0700 directory, 0600 files): never committed, deleted
 *  after review (runbook). summary.json holds only the sanitised report. */
export async function runDir(env: ExpEnv, experiment: string, runId: string): Promise<{ dir: string; raw: (name: string, content: string) => Promise<void> }> {
  const dir = join(env.outDir, `${experiment}-${runId}`);
  await mkdir(join(dir, 'raw'), { recursive: true, mode: 0o700 });
  return { dir, raw: (name, content) => writeFile(join(dir, 'raw', name), content, { mode: 0o600 }) };
}

export async function writeReport(dir: string, report: ExperimentReport): Promise<string> {
  await writeFile(join(dir, 'summary.json'), JSON.stringify(report, null, 2), { mode: 0o600 });
  return toMarkdown(report);
}

/** The block the owner pastes into docs/v2/device-experiments.md, under the experiment's heading. */
export function toMarkdown(r: ExperimentReport): string {
  const verdict = r.criteria.every((c) => c.pass === true) ? 'PASS' : r.criteria.some((c) => c.pass === false) ? 'FAIL' : 'PARTIAL';
  const lines = [
    `Status: **${verdict}** — run ${r.runId}, ${r.startedAt.slice(0, 16)}Z → ${r.finishedAt.slice(0, 16)}Z`,
    `Device: ${r.device.model}, Android ${r.device.androidVersion} (${r.device.buildId}); apps: ${Object.entries(r.apps).map(([p, v]) => `${p} ${v ?? 'absent'}`).join(', ') || '—'}`,
    '',
    '| Criterion | Expected | Observed | Pass |',
    '|---|---|---|---|',
    ...r.criteria.map((c) => `| ${c.name} | ${c.expected} | ${c.observed.replace(/\|/g, '\\|')} | ${c.pass === null ? '—' : c.pass ? 'yes' : 'no'} |`),
    '',
    ...Object.entries(r.decisions).map(([k, v]) => `- \`${k}\`: \`${v}\``),
    ...r.notes.map((n) => `- ${n}`),
  ];
  for (const [name, recs] of Object.entries(r.sanitized)) {
    lines.push('', `<details><summary>${name} (sanitised)</summary>`, '', '```text', ...recs.flatMap((rec) => [...rec, '']), '```', '</details>');
  }
  return lines.join('\n');
}
```

`v2/experiments/phone/src/lib/prompt.ts`:

```ts
// v2/experiments/phone/src/lib/prompt.ts
import { createInterface } from 'node:readline/promises';

/** The operator's hands: every manual step is announced, then waited for. */
export interface Operator { say(text: string): void; step(instruction: string): Promise<void>; ask(question: string): Promise<string> }

export function consoleOperator(): Operator & { close(): void } {
  const rl = createInterface({ input: process.stdin, output: process.stdout });
  return {
    say: (text) => console.log(text),
    step: async (instruction) => { await rl.question(`\n>>> ${instruction}\n    press Enter when done `); },
    ask: async (question) => (await rl.question(`\n??? ${question} `)).trim(),
    close: () => rl.close(),
  };
}
```

`v2/experiments/phone/src/lib/ui.ts`:

```ts
// v2/experiments/phone/src/lib/ui.ts
import { execOut, type ExpEnv } from './device';

export interface UiNode { cls: string; text: string; resourceId: string; contentDesc: string; enabled: boolean; focused: boolean; bounds: string; pkg: string }

const decode = (s: string): string => s.replace(/&#(\d+);/g, (_m, n: string) => String.fromCodePoint(Number(n)))
  .replace(/&quot;/g, '"').replace(/&apos;/g, "'").replace(/&lt;/g, '<').replace(/&gt;/g, '>').replace(/&amp;/g, '&');
const attr = (node: string, name: string): string => decode(new RegExp(`\\s${name}="([^"]*)"`).exec(node)?.[1] ?? '');

/** The <node …> elements of a uiautomator / Appium page source, with the attributes the experiments compare. */
export function uiNodes(xml: string): UiNode[] {
  return [...xml.matchAll(/<node\b[^>]*>/g)].map((m) => {
    const n = m[0];
    return {
      cls: attr(n, 'class'), text: attr(n, 'text'), resourceId: attr(n, 'resource-id'), contentDesc: attr(n, 'content-desc'),
      enabled: attr(n, 'enabled') === 'true', focused: attr(n, 'focused') === 'true', bounds: attr(n, 'bounds'), pkg: attr(n, 'package'),
    };
  });
}

/** `uiautomator dump /dev/tty` (read-only; the raw-adb path, no Appium): retried once, as v1 did, when the screen moves. */
export async function rawUiDump(env: ExpEnv): Promise<string | null> {
  for (let attempt = 1; attempt <= 2; attempt++) {
    const r = await execOut(env, ['uiautomator', 'dump', '/dev/tty'], { marker: 'UI hierchary dumped to', timeoutMs: 20_000 });
    if (r.ok) return r.text.slice(0, r.text.lastIndexOf('</hierarchy>') + '</hierarchy>'.length);
    await new Promise((res) => setTimeout(res, 700));
  }
  return null;
}

/** A UI node as it may appear in a report: structure, never text other than our own token. */
export function sanitizeNode(n: UiNode, tokens: readonly string[]): string {
  const t = tokens.some((tok) => n.text.includes(tok)) ? n.text : n.text === '' ? '' : `<${n.text.length} chars>`;
  return `${n.cls} id=${n.resourceId || '-'} desc=${n.contentDesc ? `<${n.contentDesc.length} chars>` : '-'} text=${t || '-'} enabled=${String(n.enabled)} bounds=${n.bounds}`;
}
```

`v2/experiments/phone/src/lib/notif.ts`:

```ts
// v2/experiments/phone/src/lib/notif.ts
import { execOut, sleep, type ExpEnv, type ShellResult } from './device';
import { recordPackage, splitRecords, type RawRecord } from './sanitize';

/** contracts §6.5(e) marker (plan 05 Contract addition): the dump header, printed even with no notification at all. */
export const NOTIFICATION_DUMP_MARKER = 'Current Notification Manager state';

export function dumpFamily(env: ExpEnv, family: string, timeoutMs = 2_000): Promise<ShellResult> {
  return execOut(env, ['dumpsys', 'notification', '--noredact', 'p', family], { marker: NOTIFICATION_DUMP_MARKER, timeoutMs });
}

export const keyOf = (r: RawRecord): string => /key=(\S+?)[:)]/.exec(r.header)?.[1] ?? r.header;

/** Polls `family` every second for up to `windowMs` and returns the records of `pkg` (exact) that are new or changed
 *  since `before`, plus every raw dump it took (for the raw capture). */
export async function watchFor(env: ExpEnv, family: string, pkg: string, before: ReadonlyMap<string, string>, windowMs: number,
  until?: (records: RawRecord[]) => boolean): Promise<{ records: RawRecord[]; dumps: string[]; foundAtMs: number | null }> {
  const started = performance.now();
  const dumps: string[] = [];
  let records: RawRecord[] = [];
  while (performance.now() - started < windowMs) {
    const r = await dumpFamily(env, family);
    if (r.ok) {
      dumps.push(r.text);
      records = splitRecords(r.text).filter((rec) => recordPackage(rec) === pkg && before.get(keyOf(rec)) !== rec.lines.join('\n'));
      if (records.length > 0 && (!until || until(records))) return { records, dumps, foundAtMs: Math.round(performance.now() - started) };
    }
    await sleep(1_000);
  }
  return { records, dumps, foundAtMs: null };
}

/** key → body of every current record of `pkg`, to diff against later. */
export async function snapshotRecords(env: ExpEnv, family: string, pkg: string): Promise<Map<string, string>> {
  const r = await dumpFamily(env, family);
  const out = new Map<string, string>();
  if (r.ok) for (const rec of splitRecords(r.text)) if (recordPackage(rec) === pkg) out.set(keyOf(rec), rec.lines.join('\n'));
  return out;
}

export const field = (r: RawRecord, re: RegExp): string | null => {
  for (const l of r.lines) { const m = re.exec(l); if (m?.[1] !== undefined) return m[1]; }
  return null;
};
```

`v2/experiments/phone/src/lib/info.ts`:

```ts
// v2/experiments/phone/src/lib/info.ts
import { execOut, type ExpEnv } from './device';

export async function deviceInfo(env: ExpEnv): Promise<{ model: string; androidVersion: string; buildId: string }> {
  const get = async (p: string): Promise<string> => (await execOut(env, ['getprop', p])).text.trim() || '?';
  return { model: await get('ro.product.model'), androidVersion: await get('ro.build.version.release'), buildId: await get('ro.build.id') };
}

/** versionName of each package (`dumpsys package` is read-only system metadata; it does not touch the app). */
export async function appVersions(env: ExpEnv, packages: readonly string[]): Promise<Record<string, string | null>> {
  const out: Record<string, string | null> = {};
  for (const p of packages) out[p] = /versionName=(\S+)/.exec((await execOut(env, ['dumpsys', 'package', p])).text)?.[1] ?? null;
  return out;
}

export async function foregroundPackage(env: ExpEnv): Promise<string | null> {
  const m = /^\s*mCurrentFocus=Window\{[0-9a-f]+ u\d+ ([^/ }]+)/m.exec((await execOut(env, ['dumpsys', 'window', 'displays'])).text);
  return m?.[1] ?? null;
}
```

`v2/experiments/phone/src/lib/appium.ts`:

```ts
// v2/experiments/phone/src/lib/appium.ts
import { remote } from 'webdriverio';
import type { ExpEnv } from './device';

export type Session = Awaited<ReturnType<typeof remote>>;

/** One UiAutomator2 session on the running jeeta-appium (127.0.0.1:4723), attached to the current screen (noReset,
 *  no app launched). Capabilities as proven in plan 05 against Appium 3 + uiautomator2 8.7.0. */
export function openSession(env: ExpEnv): Promise<Session> {
  const url = new URL(env.appiumUrl);
  return remote({
    hostname: url.hostname, port: Number(url.port || '4723'), path: '/', logLevel: 'warn',
    capabilities: {
      platformName: 'Android', 'appium:automationName': 'UiAutomator2', 'appium:udid': env.serial, 'appium:noReset': true,
      'appium:newCommandTimeout': 600, 'appium:systemPort': 8200, 'appium:disableWindowAnimation': true,
    },
  });
}
```

`v2/experiments/phone/src/lib/channels.ts`:

```ts
// v2/experiments/phone/src/lib/channels.ts
/** The two channels as the experiments see them (contracts §6.5(h) PACKAGE_PROFILE, NOTIFICATION_PACKAGE_FAMILIES). */
export interface ChannelPair { channel: 'WHATSAPP' | 'INSTAGRAM'; business: string; probe: string; family: string }
export const CHANNELS: readonly ChannelPair[] = [
  { channel: 'WHATSAPP', business: 'com.whatsapp.w4b', probe: 'com.whatsapp', family: 'com.whatsapp' },
  { channel: 'INSTAGRAM', business: 'com.instagram.android', probe: 'com.instagram.lite', family: 'com.instagram' },
];
export const META_PACKAGES = ['com.whatsapp.w4b', 'com.whatsapp', 'com.instagram.android', 'com.instagram.lite'] as const;

/** Run-time identities of the owner's accounts: typed into the terminal, never committed (spec §10.6). */
export interface Identities { probeWaDigits: string; businessWaDigits: string; probeIgUser: string; businessIgUser: string }
export function identitiesFromEnv(): Identities {
  const need = (k: string): string => {
    const v = process.env[k];
    if (!v) throw new Error(`set ${k} for this run (it is never written to the repository)`);
    return v;
  };
  return {
    probeWaDigits: need('EXP_PROBE_WA_DIGITS').replace(/\D/g, ''), businessWaDigits: need('EXP_BUSINESS_WA_DIGITS').replace(/\D/g, ''),
    probeIgUser: need('EXP_PROBE_IG_USERNAME').replace(/^@/, ''), businessIgUser: need('EXP_BUSINESS_IG_USERNAME').replace(/^@/, ''),
  };
}
```

- [ ] **Step 4: Run them and see them pass**

Run from `v2/`: `pnpm --filter @jeeta/phone-experiments test && pnpm check:catalog && pnpm exec tsc -b experiments/phone`
Expected: `Tests: 9 passed, 9 total`; `catalog check OK (…)`; `tsc -b` silent.

- [ ] **Step 5: Commit**

```bash
git add v2/experiments/phone v2/pnpm-workspace.yaml v2/pnpm-lock.yaml v2/tsconfig.json v2/tsconfig.build.json v2/tools/check-catalog.cjs \
  && git commit -m "feat(v2-phone): add the device-experiment helpers with the sanitiser and the risk-gate check"
```

### Task 23: Experiments 1 and 9 and the 72-hour charge-limit check (no Meta app)

**Files:**
- Create: `v2/experiments/phone/src/exp1-notification-poll.ts`, `v2/experiments/phone/src/exp9-power-on.ts`, `v2/experiments/phone/src/cap-charge-limit.ts`, `v2/experiments/phone/src/run.ts`

**Interfaces:**
- Consumes: the helpers of Task 22.
- Produces: `exp1(env: ExpEnv, op: Operator): Promise<ExperimentReport>` (decision keys `D-NOTIF-DUMP-MARKER`, `D-NOTIF-POLL-1HZ`), `exp9(env, op)` (`D-POWER-ON-AFTER-DRAIN`) and `stateOf(env): Promise<string>` (the serial's `host:devices` state, `absent` or `adb-server-down`); `cap(env, op)` (`D-CHARGE-CAP-HOLDS`, `D-CAP-BATTERY-STATUS`, `D-CAP-MIN-LEVEL`, `D-ADB-AUTH-AFTER-REBOOT`, `D-ADB-AUTH-72H`); the CLI `node <dir>/dist/run.js exp1|exp9|cap`.

Experiment 1 (spec §7.5 #1) needs no Meta app: it posts ten synthetic `MessagingStyle` notifications from the shell
package (`cmd notification post -S messaging`), polls `dumpsys notification --noredact p com.android.shell` once a
second for 10 minutes, and records p50/p95/p99/max (pass: p95 ≤ 400 ms, p99 ≤ 800 ms, no failed poll, all ten records
in ≥ 99 % of polls, a new notification seen ≤ 2 s after posting), the adb process count and zombies on the host,
the battery temperature change (≤ +2 °C) and SystemUI's janky frames; it confirms that the header line is in every
dump (`D-NOTIF-DUMP-MARKER`). Experiment 9 (spec §7.5 #9) watches `host:devices` every 10 s while the owner lets the
battery run empty and then restores power, and records whether the phone came back by itself
(`D-POWER-ON-AFTER-DRAIN` = `auto` | `manual`). The charge-limit check `cap` is spec §12.2's "şarj sınırının
tuttuğu 72 saatlik deneyle doğrulanır" on the purchased model (research android-24x7-ops X7, with X1's restart half,
spec §15.2): one restart by the owner (the USB authorisation must survive it), then `dumpsys battery` every 5 min for
72 h while plugged; it records whether the level stays at 75–81 % after the first day, the status Android reports at
the limit and the lowest level there (they check `CHARGE_CAP_GUARD_PCT` = 78 of contracts C6, so that
`monitor.not-charging` stays quiet at the limit), the temperature, and whether the authorisation lasted 72 h. All
three are gate-free.

- [ ] **Step 1: Write the failing check — the runner that names both experiments**

```ts
// v2/experiments/phone/src/run.ts
// `node dist/run.js <exp1|exp2|exp3|exp4|exp5|exp6|exp9|cap> [--newline]` as user jeeta-phone on the machine (runbook).
import { expEnv } from './lib/device';
import { requireRiskAccepted } from './lib/gate';
import { consoleOperator } from './lib/prompt';
import { runDir, writeReport, type ExperimentReport } from './lib/report';
import { cap } from './cap-charge-limit';
import { exp1 } from './exp1-notification-poll';
import { exp9 } from './exp9-power-on';

/** Experiments 2–6 touch the Meta apps: only after the risk acceptance (spec §7.5, §10.3). */
const GATED = new Set(['exp2', 'exp3', 'exp4', 'exp5', 'exp6']);

async function main(argv: readonly string[]): Promise<number> {
  const [name] = argv;
  const env = expEnv();
  const op = consoleOperator();
  try {
    if (name && GATED.has(name)) await requireRiskAccepted(env.healthUrl);
    let report: ExperimentReport;
    if (name === 'exp1') report = await exp1(env, op);
    else if (name === 'exp9') report = await exp9(env, op);
    else if (name === 'cap') report = await cap(env, op);
    else { console.log('usage: run.js exp1|exp9|cap (Tasks 24-25 add exp2-exp6)'); return 64; }
    const { dir } = await runDir(env, report.experiment, report.runId);
    console.log(`\n----- paste under "${report.experiment}" in docs/v2/device-experiments.md -----\n${await writeReport(dir, report)}\n-----\nsummary: ${dir}/summary.json (raw captures in ${dir}/raw: review, then delete)`);
    return 0;
  } finally {
    op.close();
  }
}

main(process.argv.slice(2)).then((c) => process.exit(c), (e: unknown) => { console.error(e instanceof Error ? e.message : e); process.exit(1); });
```

(save as `v2/experiments/phone/src/run.ts`)

- [ ] **Step 2: Run it and see it fail**

Run from `v2/`: `pnpm exec tsc -b experiments/phone`
Expected: FAIL with `error TS2307: Cannot find module './cap-charge-limit'`, `Cannot find module './exp1-notification-poll'` and `Cannot find module './exp9-power-on'`.

- [ ] **Step 3: Implement**

`v2/experiments/phone/src/exp1-notification-poll.ts`:

```ts
// v2/experiments/phone/src/exp1-notification-poll.ts
// Spec §7.5 experiment 1: the notification poll once a second for 10 minutes — duration (p95 ≤ 400 ms) and side
// effects. Gate-free: it polls the SHELL package's own synthetic MessagingStyle notifications (no Meta app is touched);
// experiment 2 repeats the timing on the two real package families once the risk acceptance is recorded.
import { execOut, host, sleep, type ExpEnv } from './lib/device';
import { deviceInfo } from './lib/info';
import { dumpFamily, NOTIFICATION_DUMP_MARKER } from './lib/notif';
import type { Operator } from './lib/prompt';
import { newRunId, runDir, type ExperimentReport } from './lib/report';
import { sanitizeDump, splitRecords } from './lib/sanitize';
import { summarize } from './lib/stats';

const POLLS = 600;
const SHELL = 'com.android.shell';

async function adbProcesses(): Promise<number> {
  const out = (await host('/usr/bin/pgrep', ['-c', '-x', 'adb'])).trim();
  return out === '' ? 0 : Number(out);
}
async function zombies(): Promise<number> {
  return (await host('/usr/bin/ps', ['-eo', 'stat=,comm='])).split('\n').filter((l) => /^Z/.test(l.trim()) && /adb/.test(l)).length;
}
async function batteryTenths(env: ExpEnv): Promise<number | null> {
  const m = /^\s*temperature: (\d+)$/m.exec((await execOut(env, ['dumpsys', 'battery'])).text);
  return m?.[1] ? Number(m[1]) : null;
}
async function jankyFrames(env: ExpEnv): Promise<number | null> {
  const m = /Janky frames: (\d+)/.exec((await execOut(env, ['dumpsys', 'gfxinfo', 'com.android.systemui'])).text);
  return m?.[1] ? Number(m[1]) : null;
}
function post(env: ExpEnv, token: string, i: number): Promise<unknown> {
  return execOut(env, ['cmd', 'notification', 'post', '-S', 'messaging', '--conversation', `Exp1 ${i}`, '--message', `Probe:${token} ${i} çğıİöşü 😀`, `jeeta-exp1-${i}`, `${token} ${i}`], { marker: /[\s\S]*/ });
}

export async function exp1(env: ExpEnv, op: Operator): Promise<ExperimentReport> {
  const runId = newRunId();
  const token = `JEETA-EXP1-${runId}`;
  const startedAt = new Date().toISOString();
  const { raw } = await runDir(env, 'exp1', runId);
  const before = { adb: await adbProcesses(), zombies: await zombies(), temp: await batteryTenths(env), jank: await jankyFrames(env) };
  for (let i = 1; i <= 10; i++) await post(env, token, i);
  await sleep(2_000);
  op.say(`polling ${POLLS} times, once a second (about ${Math.round(POLLS / 60)} min)…`);
  const durations: number[] = [];
  let failures = 0;
  let allTen = 0;
  let headerAlways = true;
  let postedAt: number | null = null;
  let detectedMs: number | null = null;
  let firstDump = '';
  for (let i = 0; i < POLLS; i++) {
    const tickStart = performance.now();
    const r = await dumpFamily(env, SHELL);
    durations.push(r.durationMs);
    if (!r.ok) failures++;
    else {
      if (!r.text.includes(NOTIFICATION_DUMP_MARKER)) headerAlways = false;
      if (i === 0) firstDump = r.text;
      const ours = splitRecords(r.text).filter((rec) => rec.lines.some((l) => l.includes(token)));
      if (ours.length >= 10) allTen++;
      if (postedAt !== null && detectedMs === null && r.text.includes(`${token} 11`)) detectedMs = Math.round(performance.now() - postedAt);
    }
    if (i === POLLS / 2) { await post(env, token, 11); postedAt = performance.now(); }
    await sleep(Math.max(0, 1_000 - (performance.now() - tickStart)));
  }
  await raw('first-dump.txt', firstDump);
  const after = { adb: await adbProcesses(), zombies: await zombies(), temp: await batteryTenths(env), jank: await jankyFrames(env) };
  const s = summarize(durations);
  await op.step('Clear the eleven "Exp1" notifications from the notification shade (swipe them away).');
  return {
    experiment: 'exp1', runId, startedAt, finishedAt: new Date().toISOString(), device: await deviceInfo(env), apps: {},
    criteria: [
      { name: 'poll duration p95', expected: '≤ 400 ms', observed: `${s.p95} ms (p50 ${s.p50}, p99 ${s.p99}, max ${s.max}, n ${s.n})`, pass: s.p95 <= 400 },
      { name: 'poll duration p99', expected: '≤ 800 ms', observed: `${s.p99} ms`, pass: s.p99 <= 800 },
      { name: 'failed polls', expected: '0', observed: String(failures), pass: failures === 0 },
      { name: 'all 10 records visible', expected: '≥ 99 % of polls', observed: `${allTen}/${POLLS}`, pass: allTen >= POLLS * 0.99 },
      { name: 'new notification detected', expected: '≤ 2000 ms after posting', observed: detectedMs === null ? 'never' : `${detectedMs} ms`, pass: detectedMs !== null && detectedMs <= 2_000 },
      { name: 'adb processes / zombies on the host', expected: 'not growing / 0', observed: `${before.adb}→${after.adb} / ${after.zombies}`, pass: after.adb <= before.adb && after.zombies === 0 },
      { name: 'battery temperature change', expected: '≤ +2 °C', observed: before.temp === null || after.temp === null ? 'unread' : `${(after.temp - before.temp) / 10} °C`, pass: before.temp === null || after.temp === null ? null : after.temp - before.temp <= 20 },
      { name: 'SystemUI janky frames', expected: 'recorded (no visible jank)', observed: `${String(before.jank)}→${String(after.jank)}`, pass: null },
    ],
    decisions: { 'D-NOTIF-DUMP-MARKER': headerAlways ? NOTIFICATION_DUMP_MARKER : 'NOT_CONFIRMED', 'D-NOTIF-POLL-1HZ': s.p95 <= 400 && failures === 0 ? 'yes' : 'no' },
    notes: ['Synthetic shell notifications only; the real WhatsApp/Instagram families are timed in experiment 2.'],
    sanitized: { 'first dump, records of this run': sanitizeDump(firstDump, [token], SHELL).slice(0, 2) },
  };
}
```

`v2/experiments/phone/src/exp9-power-on.ts`:

```ts
// v2/experiments/phone/src/exp9-power-on.ts
// Spec §7.5 experiment 9 (gate-free, hours): after the battery is completely drained and power returns, does the
// phone switch itself on? The script watches the adb device list every 10 s and logs every change with its time.
import { createConnection } from 'node:net';
import { execOut, sleep, type ExpEnv } from './lib/device';
import { deviceInfo } from './lib/info';
import type { Operator } from './lib/prompt';
import { newRunId, runDir, type ExperimentReport } from './lib/report';

/** host:devices over the adb host protocol (no adb process): '<state>' of the serial, or 'absent'. Also used by cap. */
export function stateOf(env: ExpEnv): Promise<string> {
  return new Promise((resolve) => {
    let buf = '';
    const s = createConnection({ host: '127.0.0.1', port: env.adbPort });
    s.setEncoding('latin1');
    const done = (v: string): void => { s.destroy(); resolve(v); };
    s.on('connect', () => s.write('000chost:devices'));
    s.on('data', (c: string) => { buf += c; });
    s.on('end', () => {
      const line = buf.slice(8).split('\n').find((l) => l.startsWith(`${env.serial}\t`));
      done(line ? (line.split('\t')[1] ?? 'unknown') : 'absent');
    });
    s.on('error', () => done('adb-server-down'));
  });
}

export async function exp9(env: ExpEnv, op: Operator): Promise<ExperimentReport> {
  const runId = newRunId();
  const startedAt = new Date().toISOString();
  const { raw } = await runDir(env, 'exp9', runId);
  const device = await deviceInfo(env);
  const log: string[] = [];
  const mark = (what: string): void => { const line = `${new Date().toISOString()} ${what}`; log.push(line); op.say(line); };
  await op.step('Remove the phone\'s power (switch its hub port off, or unplug the USB cable) and leave the screen on; the script now waits until the phone has died (adb shows it absent for 10 min).');
  mark('power removed');
  let absentSince: number | null = null;
  while (absentSince === null || Date.now() - absentSince < 600_000) {
    const st = await stateOf(env);
    if (st === 'absent' || st === 'adb-server-down') absentSince ??= Date.now(); else absentSince = null;
    await sleep(10_000);
  }
  mark('phone absent for 10 min');
  await op.step('Confirm on the phone itself that it is completely off (no screen, no charging animation). Then restore its power and press Enter at that moment.');
  mark('power restored');
  const restored = Date.now();
  let seenAt: number | null = null;
  let bootedAt: number | null = null;
  while (Date.now() - restored < 3_600_000 && bootedAt === null) {
    const st = await stateOf(env);
    if (st !== 'absent' && st !== 'adb-server-down' && seenAt === null) { seenAt = Date.now(); mark(`adb sees the phone: ${st}`); }
    if (st === 'device' && (await execOut(env, ['getprop', 'sys.boot_completed'])).text.trim() === '1') { bootedAt = Date.now(); mark('boot completed'); }
    await sleep(10_000);
  }
  const battery = /^\s*level: (\d+)$/m.exec((await execOut(env, ['dumpsys', 'battery'])).text)?.[1] ?? '?';
  await raw('timeline.txt', log.join('\n'));
  const manual = bootedAt === null ? (await op.ask('The phone did not boot within 1 h: did it need the power button (yes/no)?')).toLowerCase() === 'yes' : false;
  return {
    experiment: 'exp9', runId, startedAt, finishedAt: new Date().toISOString(), device, apps: {},
    criteria: [
      { name: 'switches on by itself after power returns', expected: 'yes (recorded either way)', observed: bootedAt === null ? (manual ? 'no: needed the power button' : 'no boot within 1 h') : `yes: adb after ${Math.round(((seenAt ?? bootedAt) - restored) / 1000)} s, booted after ${Math.round((bootedAt - restored) / 1000)} s`, pass: null },
      { name: 'battery after boot', expected: 'recorded', observed: `${battery} %`, pass: null },
    ],
    decisions: { 'D-POWER-ON-AFTER-DRAIN': bootedAt !== null ? 'auto' : 'manual' },
    notes: ['manual → the board says "telefon kapalı — elle açılmalı" for this state (spec §12.3), plan 14.', ...log],
    sanitized: {},
  };
}
```

`v2/experiments/phone/src/cap-charge-limit.ts`:

```ts
// v2/experiments/phone/src/cap-charge-limit.ts
// Spec §12.2 (gate-free, 72 h, no Meta app): on the purchased model the 80 % charge limit holds while the phone stays
// plugged in ("şarj sınırının tuttuğu 72 saatlik deneyle doğrulanır"; research android-24x7-ops X7), and this
// machine's USB authorisation survives a restart and 72 h (spec §15.2; X1 in part — the 8-day half is plan 14's soak).
// It also records what `dumpsys battery` reports at the limit, which checks CHARGE_CAP_GUARD_PCT of contracts C6.
import { execOut, sleep, type ExpEnv } from './lib/device';
import { deviceInfo } from './lib/info';
import type { Operator } from './lib/prompt';
import { newRunId, runDir, type ExperimentReport } from './lib/report';
import { stateOf } from './exp9-power-on';

const SAMPLE_EVERY_MS = 300_000;                 // one battery read every 5 min
const DURATION_MS = 72 * 3_600_000;              // spec §12.2: 72 h
const SETTLE_MS = 24 * 3_600_000;                // the first day may still be charging up to the limit
const AT_LIMIT_PCT = 78;                         // CHARGE_CAP_GUARD_PCT (services/phone/src/domain/device/charging.ts, C6)
const STATUS_NAMES: Readonly<Record<number, string>> = { 1: 'unknown', 2: 'charging', 3: 'discharging', 4: 'not-charging', 5: 'full' };

interface Sample { atMs: number; state: string; level: number | null; status: number | null; plugged: boolean; tempTenths: number | null }

function num(text: string, name: string): number | null {
  const m = new RegExp(`^\\s*${name}: (-?\\d+)$`, 'm').exec(text);
  return m?.[1] !== undefined ? Number(m[1]) : null;
}

async function sample(env: ExpEnv): Promise<Sample> {
  const state = await stateOf(env);
  const r = state === 'device' ? await execOut(env, ['dumpsys', 'battery'], { marker: 'Current Battery Service state:' }) : null;
  const text = r?.ok ? r.text : '';
  return {
    atMs: Date.now(), state, level: num(text, 'level'), status: num(text, 'status'),
    plugged: /^\s*(?:AC|USB|Wireless|Dock) powered: true$/m.test(text), tempTenths: num(text, 'temperature'),
  };
}

/** Waits up to 10 min for the phone to go away and come back after the owner's restart. */
async function afterRestart(env: ExpEnv): Promise<'kept' | 'lost' | 'no-boot'> {
  const started = Date.now();
  let gone = false;
  while (Date.now() - started < 600_000) {
    const st = await stateOf(env);
    if (st !== 'device') gone = true;
    if (gone && st === 'unauthorized') return 'lost';
    if (gone && st === 'device' && (await execOut(env, ['getprop', 'sys.boot_completed'])).text.trim() === '1') return 'kept';
    await sleep(5_000);
  }
  return 'no-boot';
}

export async function cap(env: ExpEnv, op: Operator): Promise<ExperimentReport> {
  const runId = newRunId();
  const startedAt = new Date().toISOString();
  const { raw } = await runDir(env, 'cap', runId);
  const device = await deviceInfo(env);
  await op.step('Turn the 80 % charge limit on (runbook §1 step 5), keep the phone plugged into its hub port, restart it once from its power menu (Restart) and press Enter at that moment.');
  const restart = await afterRestart(env);
  op.say(`after the restart the USB authorisation is: ${restart}. Sampling the battery every 5 min for 72 h — leave the phone plugged in and untouched.`);
  const samples: Sample[] = [];
  const t0 = Date.now();
  while (Date.now() - t0 < DURATION_MS) {
    samples.push(await sample(env));
    await sleep(SAMPLE_EVERY_MS);
  }
  await raw('samples.ndjson', samples.map((s) => JSON.stringify(s)).join('\n'));
  const settled = samples.filter((s) => s.atMs - t0 >= SETTLE_MS && s.level !== null && s.plugged);
  const levels = settled.map((s) => s.level ?? 0);
  const min = levels.length > 0 ? Math.min(...levels) : null;
  const max = levels.length > 0 ? Math.max(...levels) : null;
  const holds = min === null || max === null ? 'unread' : min >= 75 && max <= 81 ? 'yes' : 'no';
  const counts = new Map<string, number>();
  for (const s of settled) {
    if ((s.level ?? 0) < AT_LIMIT_PCT || s.status === null) continue;
    const name = STATUS_NAMES[s.status] ?? 'unknown';
    counts.set(name, (counts.get(name) ?? 0) + 1);
  }
  const status = [...counts.entries()].sort((a, b) => b[1] - a[1])[0]?.[0] ?? 'unread';
  const temps = settled.map((s) => s.tempTenths).filter((t): t is number => t !== null);
  const maxTemp = temps.length > 0 ? Math.max(...temps) : null;
  const auth72 = samples.some((s) => s.state === 'unauthorized') ? 'lost' : 'kept';
  const reached100 = samples.some((s) => s.level === 100);
  return {
    experiment: 'cap', runId, startedAt, finishedAt: new Date().toISOString(), device, apps: {},
    criteria: [
      { name: 'USB authorisation after a restart', expected: 'kept (device, never unauthorized)', observed: restart, pass: restart === 'kept' },
      { name: 'USB authorisation for 72 h', expected: 'never unauthorized', observed: auth72, pass: auth72 === 'kept' },
      { name: 'level at the limit (last 48 h, plugged)', expected: '75–81 %', observed: min === null ? 'unread' : `${min}–${max ?? min} % (${levels.length} samples)`, pass: holds === 'unread' ? null : holds === 'yes' },
      { name: 'battery temperature at the limit (last 48 h)', expected: '≤ 35 °C', observed: maxTemp === null ? 'unread' : `max ${maxTemp / 10} °C`, pass: maxTemp === null ? null : maxTemp <= 350 },
      { name: 'status reported at the limit', expected: 'recorded', observed: [...counts.entries()].map(([k, v]) => `${k} ${v}`).join(', ') || 'unread', pass: null },
      { name: 'a full charge to 100 % (Pixel cycle)', expected: 'recorded', observed: reached100 ? 'yes' : 'no', pass: null },
    ],
    decisions: {
      'D-CHARGE-CAP-HOLDS': holds, 'D-CAP-BATTERY-STATUS': status, 'D-CAP-MIN-LEVEL': min === null ? 'unread' : String(min),
      'D-ADB-AUTH-AFTER-REBOOT': restart, 'D-ADB-AUTH-72H': auth72,
    },
    notes: ['Gate-free: adb host-protocol reads, `dumpsys battery` and `getprop` only; no Meta app is touched.'],
    sanitized: {},
  };
}
```

- [ ] **Step 4: Run it and see it pass**

Run from `v2/`: `pnpm exec tsc -b experiments/phone && pnpm --filter @jeeta/phone-experiments build && node experiments/phone/dist/run.js; echo "exit $?"`
Expected: `tsc` silent; the build silent; the last command, run without `EXP_SERIAL`, prints `set EXP_SERIAL to the phone's adb serial (…)` and `exit 1`.

The owner runs them on the machine (runbook §9): `exp1` takes about 11 minutes; `cap` 72 hours plugged in; `exp9`
up to a day, last.

- [ ] **Step 5: Commit**

```bash
git add v2/experiments/phone/src/exp1-notification-poll.ts v2/experiments/phone/src/exp9-power-on.ts \
  v2/experiments/phone/src/cap-charge-limit.ts v2/experiments/phone/src/run.ts \
  && git commit -m "feat(v2-phone): add experiment 1, experiment 9 and the 72-hour charge-limit check"
```

### Task 24: Experiments 2 and 3 (after the risk acceptance)

**Files:**
- Create: `v2/experiments/phone/src/exp2-notification-fields.ts`, `v2/experiments/phone/src/exp3-open-and-muted.ts`
- Modify: `v2/experiments/phone/src/run.ts`

**Interfaces:**
- Consumes: the helpers of Task 22; `run.ts` of Task 23.
- Produces: `exp2(env, op)` (keys `D-NOTIF-TEXT-IN-DUMP-WA|IG`, `D-NOTIF-TIME-IN-DUMP-WA|IG`, `D-NOTIF-STABLE-ID-WA|IG`, `D-NOTIF-LONG-TEXT-CHARS-WA|IG`, `D-NOTIF-GROUP-FLAG-WA`, `D-NOTIF-{EDIT,DELETE,REACTION,MISSED-CALL,VOICE-NOTE}-{WA,IG}`, `D-NOTIF-GROUP-WA`, `D-NOTIF-FILTER-SUBSTRING`, `D-NOTIF-SOURCE`); `exp3(env, op)` (keys `D-OPEN-CHAT-NOTIFIES-WA|IG`, `D-MUTED-CHAT-NOTIFIES-WA|IG`).

Both touch the Meta apps and refuse to start before the risk acceptance (`run.ts` checks `phone.control` =
`ACCEPTED`). The owner sends from the PROBE apps (our own accounts) by hand; the script watches the BUSINESS
package's notification records and keeps, in the sanitised report, only records of the exact package that carry the
run's token. Experiment 2 (spec §7.5 #2) finds which fields hold the message text (`android.messages` bundles), its
time and a stable conversation id (shortcut, tag or key), how an edit, a delete, a reaction, a missed call, a voice
note and a WhatsApp group message appear, whether `p <family>` is a prefix filter, and repeats the poll timing on the
two real families; `D-NOTIF-SOURCE` = `listener-app` when the dump lacks the text, the time or a stable id.
Experiment 3 (spec §7.5 #3) needs a second device logged in as the PROBE accounts: with one screen the probe app
cannot type while the business chat is open (spec problem recorded by this plan).

- [ ] **Step 1: Write the failing check**

In `v2/experiments/phone/src/run.ts`:

- after `import { exp1 } from './exp1-notification-poll';` add
  `import { exp2 } from './exp2-notification-fields';` and `import { exp3 } from './exp3-open-and-muted';`
- after `    if (name === 'exp1') report = await exp1(env, op);` add
  `    else if (name === 'exp2') report = await exp2(env, op);` and `    else if (name === 'exp3') report = await exp3(env, op);`
- `console.log('usage: run.js exp1|exp9|cap (Tasks 24-25 add exp2-exp6)')` → `console.log('usage: run.js exp1|exp2|exp3|exp9|cap (Task 25 adds exp4-exp6)')`

- [ ] **Step 2: Run it and see it fail**

Run from `v2/`: `pnpm exec tsc -b experiments/phone`
Expected: FAIL with `error TS2307: Cannot find module './exp2-notification-fields'` and `Cannot find module './exp3-open-and-muted'`.

- [ ] **Step 3: Implement**

`v2/experiments/phone/src/exp2-notification-fields.ts`:

```ts
// v2/experiments/phone/src/exp2-notification-fields.ts
// Spec §7.5 experiment 2 (gated): in which fields of `dumpsys notification --noredact` the message text, its time
// and a stable conversation id sit, for WhatsApp Business and Instagram; how an edit, a delete, a reaction, a missed
// call, a voice note and a group message look; whether the package filter is a substring match; poll timing on the
// two real families. The operator sends from the PROBE app by hand; the script watches the BUSINESS package.
import { execOut, sleep, type ExpEnv } from './lib/device';
import { CHANNELS, identitiesFromEnv, META_PACKAGES, type ChannelPair } from './lib/channels';
import { appVersions, deviceInfo } from './lib/info';
import { dumpFamily, field, keyOf, snapshotRecords, watchFor } from './lib/notif';
import type { Operator } from './lib/prompt';
import { newRunId, runDir, type Criterion, type ExperimentReport } from './lib/report';
import { recordPackage, sanitizeRecord, splitRecords, type RawRecord } from './lib/sanitize';
import { summarize } from './lib/stats';

const LONG_LENGTH = 1_100;

interface CaseResult { id: string; records: RawRecord[]; foundAtMs: number | null }

async function runCase(env: ExpEnv, op: Operator, pair: ChannelPair, id: string, instruction: string, token: string | null,
  raw: (n: string, c: string) => Promise<void>): Promise<CaseResult> {
  const before = await snapshotRecords(env, pair.family, pair.business);
  await op.step(instruction);
  const seen = await watchFor(env, pair.family, pair.business, before, 30_000, (recs) => token === null || recs.some((r) => r.lines.some((l) => l.includes(token))));
  await raw(`${pair.channel}-${id}.txt`, seen.dumps.at(-1) ?? '');
  const records = token === null ? seen.records : seen.records.filter((r) => r.lines.some((l) => l.includes(token)));
  return { id, records, foundAtMs: seen.foundAtMs };
}

/** Which field stays the same across the probe chat's records (spec §7.5 "kararlı konuşma anahtarı"). */
function stableId(records: readonly RawRecord[]): string {
  const values = (re: RegExp): Array<string | null> => records.map((r) => field(r, re));
  const same = (vs: Array<string | null>): boolean => vs.length >= 2 && vs.every((v) => v !== null && v !== 'null' && v === vs[0]);
  if (same(values(/^\s*shortcut=(\S+) found valid/))) return 'shortcut';
  if (same(records.map((r) => /tag=(\S+)/.exec(r.header)?.[1] ?? null))) return 'tag';
  if (same(records.map(keyOf))) return 'key';
  return 'none';
}

export async function exp2(env: ExpEnv, op: Operator): Promise<ExperimentReport> {
  const ids = identitiesFromEnv();
  const runId = newRunId();
  const startedAt = new Date().toISOString();
  const { raw } = await runDir(env, 'exp2', runId);
  const criteria: Criterion[] = [];
  const decisions: Record<string, string> = {};
  const sanitized: Record<string, string[][]> = {};
  const notes: string[] = ['Run at a quiet hour: the missed-call and voice-note cases record every new business-app record of their 30 s window (shapes only).'];

  for (const pair of CHANNELS) {
    const tag = pair.channel === 'WHATSAPP' ? 'WA' : 'IG';
    const token = `JEETA-EXP2-${runId}-${tag}`;
    const longText = `${token}-LONG ` + 'abcçdefgğhıijklmnoöprsştuüvyz '.repeat(40);
    const long = longText.slice(0, LONG_LENGTH);
    if (pair.channel === 'WHATSAPP') {
      await execOut(env, ['am', 'start', '-W', '-a', 'android.intent.action.VIEW', '-d', `https://wa.me/${ids.businessWaDigits}?text=${encodeURIComponent(long)}`, '-p', pair.probe], { marker: 'Status: ok', timeoutMs: 20_000 });
    }
    const cases: CaseResult[] = [];
    cases.push(await runCase(env, op, pair, 'text', `In the PROBE app (${pair.probe}) send to the business account exactly: ${token} çğıİöşü 😀`, token, raw));
    cases.push(await runCase(env, op, pair, 'long', pair.channel === 'WHATSAPP'
      ? `The PROBE app shows a prefilled ${LONG_LENGTH}-character message to the business: tap Send once.`
      : `In the PROBE app send a long message: paste or type at least 1,100 characters starting with ${token}-LONG`, `${token}-LONG`, raw));
    cases.push(await runCase(env, op, pair, 'edit', 'In the PROBE app edit the first message (append " düzenlendi"), if the app allows edits; otherwise press Enter.', null, raw));
    cases.push(await runCase(env, op, pair, 'delete', 'In the PROBE app delete the first message for everyone.', null, raw));
    cases.push(await runCase(env, op, pair, 'reaction', 'In the BUSINESS app reply anything by hand to the probe; then in the PROBE app react to that reply with 👍.', null, raw));
    cases.push(await runCase(env, op, pair, 'missed-call', 'From the PROBE app start a voice call to the business account and hang up after 5 seconds.', null, raw));
    cases.push(await runCase(env, op, pair, 'voice-note', 'From the PROBE app send a 2-second voice note.', null, raw));
    if (pair.channel === 'WHATSAPP') cases.push(await runCase(env, op, pair, 'group', `In a group holding both numbers (made by hand for this test), send from the PROBE: ${token}-GROUP`, `${token}-GROUP`, raw));

    const text = cases.find((c) => c.id === 'text')?.records ?? [];
    const isSummary = (r: RawRecord): boolean => (parseInt(field(r, /^\s*flags=0x([0-9a-f]+)$/) ?? '0', 16) & 0x200) !== 0;   // FLAG_GROUP_SUMMARY
    const textRecord = text.find((r) => !isSummary(r));
    const messageLine = textRecord?.lines.find((l) => /^\s*\[\d+\] Bundle\[\{/.test(l) && l.includes(token)) ?? null;
    decisions[`D-NOTIF-TEXT-IN-DUMP-${tag}`] = messageLine?.includes(`text=${token} çğıİöşü 😀`) ? 'yes' : 'no';
    decisions[`D-NOTIF-TIME-IN-DUMP-${tag}`] = messageLine && /time=\d{13}/.test(messageLine) ? 'yes' : 'no';
    decisions[`D-NOTIF-STABLE-ID-${tag}`] = stableId([...text, ...(cases.find((c) => c.id === 'long')?.records ?? [])]);
    const longRecord = cases.find((c) => c.id === 'long')?.records[0];
    const longSeen = longRecord?.lines.map((l) => /text=(JEETA-EXP2-\S+-LONG [^,]*)/.exec(l)?.[1]).find((v) => v !== undefined) ?? '';
    decisions[`D-NOTIF-LONG-TEXT-CHARS-${tag}`] = String([...longSeen].length);
    if (pair.channel === 'WHATSAPP') decisions['D-NOTIF-GROUP-FLAG-WA'] = cases.find((c) => c.id === 'group')?.records.some((r) => r.lines.some((l) => l.includes('android.isGroupConversation=Boolean (true)'))) ? 'isGroupConversation' : 'not-marked';
    for (const c of cases) {
      decisions[`D-NOTIF-${c.id.toUpperCase()}-${tag}`] = c.records.length > 0 ? 'record' : 'no-record';
      sanitized[`${pair.channel} ${c.id}`] = c.records.slice(0, 2).map((r) => sanitizeRecord(r, [token]));
    }
    criteria.push(
      { name: `${tag}: message text in android.messages of a non-summary record`, expected: 'yes', observed: decisions[`D-NOTIF-TEXT-IN-DUMP-${tag}`] ?? 'no', pass: decisions[`D-NOTIF-TEXT-IN-DUMP-${tag}`] === 'yes' },
      { name: `${tag}: message time in the dump`, expected: 'yes', observed: decisions[`D-NOTIF-TIME-IN-DUMP-${tag}`] ?? 'no', pass: decisions[`D-NOTIF-TIME-IN-DUMP-${tag}`] === 'yes' },
      { name: `${tag}: a stable conversation id`, expected: 'shortcut | tag | key', observed: decisions[`D-NOTIF-STABLE-ID-${tag}`] ?? 'none', pass: decisions[`D-NOTIF-STABLE-ID-${tag}`] !== 'none' },
      { name: `${tag}: the ${LONG_LENGTH}-char text`, expected: 'full text or the first 1,024 characters', observed: `${decisions[`D-NOTIF-LONG-TEXT-CHARS-${tag}`] ?? '0'} chars`, pass: Number(decisions[`D-NOTIF-LONG-TEXT-CHARS-${tag}`]) >= 1_024 },
    );
  }

  const wa = await dumpFamily(env, 'com.whatsapp');
  const pkgs = wa.ok ? [...new Set(splitRecords(wa.text).map(recordPackage))] : [];
  decisions['D-NOTIF-FILTER-SUBSTRING'] = pkgs.includes('com.whatsapp.w4b') ? 'yes' : 'not-observed';
  notes.push(`Packages in a "p com.whatsapp" dump: ${pkgs.join(', ') || 'none'}.`);

  const durations: number[] = [];
  for (let i = 0; i < 300; i++) {
    const t0 = performance.now();
    for (const pair of CHANNELS) durations.push((await dumpFamily(env, pair.family)).durationMs);
    await sleep(Math.max(0, 1_000 - (performance.now() - t0)));
  }
  const s = summarize(durations);
  criteria.push({ name: 'real-family poll duration p95', expected: '≤ 400 ms', observed: `${s.p95} ms (p99 ${s.p99}, n ${s.n})`, pass: s.p95 <= 400 });
  const ok = (k: string): boolean => decisions[k] === 'yes';
  decisions['D-NOTIF-SOURCE'] = ok('D-NOTIF-TEXT-IN-DUMP-WA') && ok('D-NOTIF-TIME-IN-DUMP-WA') && ok('D-NOTIF-TEXT-IN-DUMP-IG') && ok('D-NOTIF-TIME-IN-DUMP-IG')
    && decisions['D-NOTIF-STABLE-ID-WA'] !== 'none' && decisions['D-NOTIF-STABLE-ID-IG'] !== 'none' ? 'dumpsys' : 'listener-app';

  return { experiment: 'exp2', runId, startedAt, finishedAt: new Date().toISOString(), device: await deviceInfo(env),
    apps: await appVersions(env, META_PACKAGES), criteria, decisions, notes, sanitized };
}
```

`v2/experiments/phone/src/exp3-open-and-muted.ts`:

```ts
// v2/experiments/phone/src/exp3-open-and-muted.ts
// Spec §7.5 experiment 3 (gated): is a notification posted while the business chat is OPEN on screen, and while the
// chat is MUTED? With one screen the probe app cannot type while the business chat is open, so the operator sends
// from a second device logged in as the PROBE account (WhatsApp Web / instagram.com on a laptop).
import type { ExpEnv } from './lib/device';
import { CHANNELS, META_PACKAGES } from './lib/channels';
import { appVersions, deviceInfo } from './lib/info';
import { snapshotRecords, watchFor } from './lib/notif';
import type { Operator } from './lib/prompt';
import { newRunId, runDir, type Criterion, type ExperimentReport } from './lib/report';
import { sanitizeRecord } from './lib/sanitize';

export async function exp3(env: ExpEnv, op: Operator): Promise<ExperimentReport> {
  const runId = newRunId();
  const startedAt = new Date().toISOString();
  const { raw } = await runDir(env, 'exp3', runId);
  const criteria: Criterion[] = [];
  const decisions: Record<string, string> = {};
  const sanitized: Record<string, string[][]> = {};
  for (const pair of CHANNELS) {
    const tag = pair.channel === 'WHATSAPP' ? 'WA' : 'IG';
    for (const situation of ['OPEN', 'MUTED'] as const) {
      const token = `JEETA-EXP3-${runId}-${tag}-${situation}`;
      await op.step(situation === 'OPEN'
        ? `On the phone open the BUSINESS app (${pair.business}) and leave the chat with the probe open on screen.`
        : `On the phone mute the chat with the probe in the BUSINESS app (${pair.business}), then go to the home screen.`);
      const before = await snapshotRecords(env, pair.family, pair.business);
      await op.step(`From the second device, logged in as the PROBE account, send: ${token}`);
      const seen = await watchFor(env, pair.family, pair.business, before, 20_000, (recs) => recs.some((r) => r.lines.some((l) => l.includes(token))));
      await raw(`${tag}-${situation}.txt`, seen.dumps.at(-1) ?? '');
      const hit = seen.records.filter((r) => r.lines.some((l) => l.includes(token)));
      decisions[`D-${situation}-CHAT-NOTIFIES-${tag}`] = hit.length > 0 ? 'yes' : 'no';
      sanitized[`${pair.channel} ${situation}`] = hit.slice(0, 1).map((r) => sanitizeRecord(r, [token]));
      criteria.push({ name: `${tag}: notification while the chat is ${situation.toLowerCase()}`, expected: 'recorded (either answer is a result)',
        observed: hit.length > 0 ? `posted after ${seen.foundAtMs ?? '?'} ms` : 'none in 20 s', pass: null });
      if (situation === 'MUTED') await op.step(`Unmute the chat with the probe in ${pair.business} again (spec §12.3: business chats are never muted).`);
    }
  }
  return { experiment: 'exp3', runId, startedAt, finishedAt: new Date().toISOString(), device: await deviceInfo(env),
    apps: await appVersions(env, META_PACKAGES), criteria, decisions,
    notes: ['OPEN = no: the "go home after every flow and re-read the queue" rule of spec §7.5 is required (it is in the design either way).',
      'MUTED = no: a muted business chat is an alarm state (spec §7.5), detected by the doctor/notification settings, not by this dump.'],
    sanitized };
}
```

- [ ] **Step 4: Run it and see it pass; prove the gate**

Run from `v2/`: `pnpm exec tsc -b experiments/phone && pnpm --filter @jeeta/phone-experiments build && EXP_SERIAL=emulator-5554 EXP_PHONE_HEALTH_URL=http://127.0.0.1:9/health/ready node experiments/phone/dist/run.js exp2 < /dev/null; echo "exit $?"`
Expected: `tsc` and the build silent; then `the Meta risk acceptance is not recorded (or the phone service is not running): record it in the console, Kurulum > Meta riski, then run this experiment again (spec §10.3)` and `exit 1` — nothing touched the phone.

- [ ] **Step 5: Commit**

```bash
git add v2/experiments/phone/src/exp2-notification-fields.ts v2/experiments/phone/src/exp3-open-and-muted.ts v2/experiments/phone/src/run.ts \
  && git commit -m "feat(v2-phone): add experiments 2 and 3 on the notification dump, gated by the risk acceptance"
```

### Task 25: Experiments 4, 5 and 6 (after the risk acceptance)

**Files:**
- Create: `v2/experiments/phone/src/exp4-whatsapp-link.ts`, `v2/experiments/phone/src/exp5-set-value.ts`, `v2/experiments/phone/src/exp6-instagram-lite.ts`
- Modify: `v2/experiments/phone/src/run.ts`

**Interfaces:**
- Consumes: the helpers of Task 22 (`openSession`, `uiNodes`, `sanitizeNode`, `rawUiDump`); `run.ts` of Task 24.
- Produces: `exp4(env, op)` (keys `D-WA-LINK-OPENS-BUSINESS`, `D-WA-LINK-TEXT-EXACT`, `D-WA-SEND-ONE-TAP`); `exp5(env, op, opts: { newline: boolean })` (keys `D-SETVALUE-EXACT-WA|IG`, `D-SETVALUE-ENABLES-SEND-WA|IG`, `D-MAX-TEXT-WA|IG`, `D-NEWLINE-SENDS-IG`); `exp6(env, op)` (keys `D-IG-LITE-DRIVABLE`, `D-IG-PROBE-APP`); the final `run.ts` (`exp1|exp2|exp3|exp4|exp5|exp6|exp9|cap [--newline]`).

Experiment 4 (spec §7.5 #4) opens `https://wa.me/<probe digits>?text=<Turkish + emoji + metacharacters>` with
`-p com.whatsapp.w4b` (the recipient is our own PROBE number, never a customer), checks the foreground package and
that one compose field holds the text byte for byte, and lets the owner tap Send once. Experiment 5 (spec §7.5 #5)
uses an Appium session to `setValue` the exact text into each business compose field, reads it back, asks the owner
whether Send became enabled, finds the longest text kept (1,000 … 10,000 characters) and clears the field — nothing
is sent unless `--newline` (one probe-only message that tells whether a trailing newline sends on Instagram).
Experiment 6 (spec §7.5 #6) opens the business account's chat in Instagram Lite from `ig.me`, checks its accessibility
tree and `setValue`, and measures whether a business reply reaches Lite's notification within 10 s; a failure sets
`D-IG-PROBE-APP` = `work-profile` (Task 28 then runs). These calls are the experiment's own; product code holds no UI
automation in this plan (plans 11–13 build the drivers on these results).

- [ ] **Step 1: Write the failing check**

In `v2/experiments/phone/src/run.ts`:

- after `import { exp3 } from './exp3-open-and-muted';` add `import { exp4 } from './exp4-whatsapp-link';`,
  `import { exp5 } from './exp5-set-value';` and `import { exp6 } from './exp6-instagram-lite';`
- `  const [name] = argv;` → `  const [name, ...flags] = argv;`
- after `    else if (name === 'exp3') report = await exp3(env, op);` add
  `    else if (name === 'exp4') report = await exp4(env, op);`,
  `    else if (name === 'exp5') report = await exp5(env, op, { newline: flags.includes('--newline') });` and
  `    else if (name === 'exp6') report = await exp6(env, op);`
- `console.log('usage: run.js exp1|exp2|exp3|exp9|cap (Task 25 adds exp4-exp6)')` → `console.log('usage: run.js exp1|exp2|exp3|exp4|exp5|exp6|exp9|cap [--newline]')`

After the edits `run.ts` is exactly:

`v2/experiments/phone/src/run.ts`:

```ts
// v2/experiments/phone/src/run.ts
// `node dist/run.js <exp1|exp2|exp3|exp4|exp5|exp6|exp9|cap> [--newline]` as user jeeta-phone on the machine (runbook).
import { expEnv } from './lib/device';
import { requireRiskAccepted } from './lib/gate';
import { consoleOperator } from './lib/prompt';
import { runDir, writeReport, type ExperimentReport } from './lib/report';
import { cap } from './cap-charge-limit';
import { exp1 } from './exp1-notification-poll';
import { exp2 } from './exp2-notification-fields';
import { exp3 } from './exp3-open-and-muted';
import { exp4 } from './exp4-whatsapp-link';
import { exp5 } from './exp5-set-value';
import { exp6 } from './exp6-instagram-lite';
import { exp9 } from './exp9-power-on';

/** Experiments 2–6 touch the Meta apps: only after the risk acceptance (spec §7.5, §10.3). */
const GATED = new Set(['exp2', 'exp3', 'exp4', 'exp5', 'exp6']);

async function main(argv: readonly string[]): Promise<number> {
  const [name, ...flags] = argv;
  const env = expEnv();
  const op = consoleOperator();
  try {
    if (name && GATED.has(name)) await requireRiskAccepted(env.healthUrl);
    let report: ExperimentReport;
    if (name === 'exp1') report = await exp1(env, op);
    else if (name === 'exp2') report = await exp2(env, op);
    else if (name === 'exp3') report = await exp3(env, op);
    else if (name === 'exp4') report = await exp4(env, op);
    else if (name === 'exp5') report = await exp5(env, op, { newline: flags.includes('--newline') });
    else if (name === 'exp6') report = await exp6(env, op);
    else if (name === 'exp9') report = await exp9(env, op);
    else if (name === 'cap') report = await cap(env, op);
    else { console.log('usage: run.js exp1|exp2|exp3|exp4|exp5|exp6|exp9|cap [--newline]'); return 64; }
    const { dir } = await runDir(env, report.experiment, report.runId);
    console.log(`\n----- paste under "${report.experiment}" in docs/v2/device-experiments.md -----\n${await writeReport(dir, report)}\n-----\nsummary: ${dir}/summary.json (raw captures in ${dir}/raw: review, then delete)`);
    return 0;
  } finally {
    op.close();
  }
}

main(process.argv.slice(2)).then((c) => process.exit(c), (e: unknown) => { console.error(e instanceof Error ? e.message : e); process.exit(1); });
```

- [ ] **Step 2: Run it and see it fail**

Run from `v2/`: `pnpm exec tsc -b experiments/phone`
Expected: FAIL with `error TS2307: Cannot find module './exp4-whatsapp-link'`, `'./exp5-set-value'` and `'./exp6-instagram-lite'`.

- [ ] **Step 3: Implement**

`v2/experiments/phone/src/exp4-whatsapp-link.ts`:

```ts
// v2/experiments/phone/src/exp4-whatsapp-link.ts
// Spec §7.5 experiment 4 (gated): `am start -d "https://wa.me/<n>?text=<t>" -p com.whatsapp.w4b` opens the chat in
// WhatsApp BUSINESS (no chooser, not the probe app), the Turkish + emoji text lands in the compose field byte for
// byte, and one tap on Send sends it. The recipient is the PROBE number (our own account), never a customer.
import { execOut, sleep, type ExpEnv } from './lib/device';
import { identitiesFromEnv, META_PACKAGES } from './lib/channels';
import { appVersions, deviceInfo, foregroundPackage } from './lib/info';
import { snapshotRecords, watchFor } from './lib/notif';
import type { Operator } from './lib/prompt';
import { newRunId, runDir, type ExperimentReport } from './lib/report';
import { rawUiDump, sanitizeNode, uiNodes } from './lib/ui';

export async function exp4(env: ExpEnv, op: Operator): Promise<ExperimentReport> {
  const ids = identitiesFromEnv();
  const runId = newRunId();
  const startedAt = new Date().toISOString();
  const { raw } = await runDir(env, 'exp4', runId);
  const token = `JEETA-EXP4-${runId}`;
  const text = `${token} çğıİöşü 😀 a&b=c?d #e %f +g`;
  await op.step('Go to the home screen on the phone (nothing open).');
  const start = await execOut(env, ['am', 'start', '-W', '-a', 'android.intent.action.VIEW', '-d', `https://wa.me/${ids.probeWaDigits}?text=${encodeURIComponent(text)}`, '-p', 'com.whatsapp.w4b'], { marker: 'Status: ok', timeoutMs: 20_000 });
  await sleep(2_000);
  const fg = await foregroundPackage(env);
  const xml = (await rawUiDump(env)) ?? '';
  await raw('compose.xml', xml);
  const nodes = uiNodes(xml);
  const field = nodes.find((n) => n.cls === 'android.widget.EditText' && n.text === text);
  const probeBefore = await snapshotRecords(env, 'com.whatsapp', 'com.whatsapp');
  await op.step('Look at the phone: if the compose field shows the message, tap Send ONCE. If not, press Enter without tapping.');
  const delivered = await watchFor(env, 'com.whatsapp', 'com.whatsapp', probeBefore, 30_000, (recs) => recs.some((r) => r.lines.some((l) => l.includes(token))));
  const sentOneTap = (await op.ask('Did one tap on Send send the message (yes/no)?')).toLowerCase() === 'yes';
  await execOut(env, ['input', 'keyevent', 'KEYCODE_HOME'], { marker: /[\s\S]*/ });
  return {
    experiment: 'exp4', runId, startedAt, finishedAt: new Date().toISOString(), device: await deviceInfo(env), apps: await appVersions(env, META_PACKAGES),
    criteria: [
      { name: 'am start -W', expected: 'Status: ok', observed: start.ok ? 'Status: ok' : (start.error ?? 'failed'), pass: start.ok },
      { name: 'opened in', expected: 'com.whatsapp.w4b (no chooser)', observed: fg ?? 'unknown', pass: fg === 'com.whatsapp.w4b' },
      { name: 'compose field text', expected: 'byte-identical to the link text', observed: field ? `identical (${field.resourceId || 'no id'})` : 'no EditText holds the exact text', pass: field !== undefined },
      { name: 'one tap sends', expected: 'yes, and the probe app is notified', observed: `${sentOneTap ? 'yes' : 'no'}; probe notified: ${delivered.foundAtMs === null ? 'no' : `after ${delivered.foundAtMs} ms`}`, pass: sentOneTap && delivered.foundAtMs !== null },
    ],
    decisions: {
      'D-WA-LINK-OPENS-BUSINESS': fg === 'com.whatsapp.w4b' ? 'yes' : 'no',
      'D-WA-LINK-TEXT-EXACT': field ? 'yes' : 'no',
      'D-WA-SEND-ONE-TAP': sentOneTap ? 'yes' : 'no',
    },
    notes: [],
    sanitized: { 'compose screen nodes': [nodes.filter((n) => n.pkg === 'com.whatsapp.w4b').slice(0, 80).map((n) => sanitizeNode(n, [token]))] },
  };
}
```

`v2/experiments/phone/src/exp5-set-value.ts`:

```ts
// v2/experiments/phone/src/exp5-set-value.ts
// Spec §7.5 experiment 5 (gated): Appium `setValue` (ACTION_SET_TEXT) puts the exact Unicode text into the WhatsApp
// Business and Instagram compose fields and enables Send; the longest text each field keeps. Nothing is sent
// (the field is cleared), except with --newline, which sends one probe-only message to test whether a trailing
// newline is turned into Enter (spec §7.5 step 7).
import { execOut, sleep, type ExpEnv } from './lib/device';
import { identitiesFromEnv, META_PACKAGES } from './lib/channels';
import { openSession, type Session } from './lib/appium';
import { appVersions, deviceInfo } from './lib/info';
import type { Operator } from './lib/prompt';
import { newRunId, runDir, type Criterion, type ExperimentReport } from './lib/report';
import { sanitizeNode, uiNodes, type UiNode } from './lib/ui';

const LENGTHS = [1_000, 1_001, 2_000, 4_096, 4_097, 5_000, 10_000];

async function composeField(s: Session): Promise<{ count: number; set: (t: string) => Promise<string> }> {
  const count = await s.$$('//android.widget.EditText').length;
  const el = s.$('//android.widget.EditText');
  return { count, set: async (t: string) => { await el.setValue(t); return el.getText(); } };
}
/** Nodes whose enabled flag changed, or that appeared, once text was set: the send control candidates. */
function changed(before: readonly UiNode[], after: readonly UiNode[]): UiNode[] {
  const key = (n: UiNode): string => `${n.cls}|${n.resourceId}|${n.contentDesc}|${n.bounds}`;
  const prior = new Map(before.map((n) => [key(n), n]));
  return after.filter((n) => n.cls !== 'android.widget.EditText' && (!prior.has(key(n)) || prior.get(key(n))?.enabled !== n.enabled));
}

export async function exp5(env: ExpEnv, op: Operator, opts: { newline: boolean }): Promise<ExperimentReport> {
  const ids = identitiesFromEnv();
  const runId = newRunId();
  const startedAt = new Date().toISOString();
  const { raw } = await runDir(env, 'exp5', runId);
  const criteria: Criterion[] = [];
  const decisions: Record<string, string> = { 'D-NEWLINE-SENDS-IG': 'not-run' };
  const sanitized: Record<string, string[][]> = {};
  const targets = [
    { tag: 'WA', pkg: 'com.whatsapp.w4b', url: `https://wa.me/${ids.probeWaDigits}` },
    { tag: 'IG', pkg: 'com.instagram.android', url: `https://ig.me/m/${ids.probeIgUser}` },
  ];
  for (const t of targets) {
    const token = `JEETA-EXP5-${runId}-${t.tag}`;
    const text = `${token} çğıİöşü 😀 a;b 'c' $(id) & "d"`;
    await op.step(`Go to the home screen; the script then opens the chat with the PROBE account in ${t.pkg}.`);
    await execOut(env, ['am', 'start', '-W', '-a', 'android.intent.action.VIEW', '-d', t.url, '-p', t.pkg], { marker: 'Status: ok', timeoutMs: 20_000 });
    await sleep(2_000);
    const s = await openSession(env);
    try {
      const before = uiNodes(await s.getPageSource());
      const f = await composeField(s);
      const back = f.count === 1 ? await f.set(text) : '';
      const after = uiNodes(await s.getPageSource());
      await raw(`${t.tag}-before.xml`, before.map((n) => JSON.stringify(n)).join('\n'));
      const candidates = changed(before, after);
      let max = 0;
      if (f.count === 1) for (const n of LENGTHS) { if ((await f.set('x'.repeat(n))).length === n) max = n; }
      if (f.count === 1) await f.set('');
      const confirm = (await op.ask(`${t.tag}: after the text was set, did a Send button appear or become enabled on screen (yes/no)?`)).toLowerCase();
      decisions[`D-SETVALUE-EXACT-${t.tag}`] = back === text ? 'yes' : 'no';
      decisions[`D-SETVALUE-ENABLES-SEND-${t.tag}`] = confirm === 'yes' ? 'yes' : confirm === 'no' ? 'no' : 'unclear';
      decisions[`D-MAX-TEXT-${t.tag}`] = String(max);
      sanitized[`${t.tag} nodes that changed after setValue`] = [candidates.slice(0, 20).map((n) => sanitizeNode(n, [token]))];
      criteria.push(
        { name: `${t.tag}: exactly one compose field`, expected: '1', observed: String(f.count), pass: f.count === 1 },
        { name: `${t.tag}: setValue text read back`, expected: 'identical (Turkish, emoji, metacharacters)', observed: back === text ? 'identical' : `differs (${[...back].length} code points)`, pass: back === text },
        { name: `${t.tag}: Send enabled after setValue`, expected: 'yes', observed: `${confirm}; ${candidates.length} changed node(s)`, pass: confirm === 'yes' },
        { name: `${t.tag}: longest text kept`, expected: t.tag === 'WA' ? '≥ 4,096' : '≥ 1,000', observed: String(max), pass: max >= (t.tag === 'WA' ? 4_096 : 1_000) },
      );
      if (opts.newline && t.tag === 'IG') {
        await f.set(`${token}-NL\n`);
        await sleep(3_000);
        decisions['D-NEWLINE-SENDS-IG'] = (await op.ask('Did the trailing newline SEND the message to the probe (yes/no)?')).toLowerCase() === 'yes' ? 'yes' : 'no';
        await f.set('');
      }
    } finally {
      await s.deleteSession();
      await execOut(env, ['input', 'keyevent', 'KEYCODE_HOME'], { marker: /[\s\S]*/ });
    }
  }
  return { experiment: 'exp5', runId, startedAt, finishedAt: new Date().toISOString(), device: await deviceInfo(env),
    apps: await appVersions(env, META_PACKAGES), criteria, decisions,
    notes: ['A D-MAX-TEXT below the registry maxTextLength (WhatsApp 4,096, Instagram 1,000; contracts §4.1) lowers it: a Contract change owned by plan 13 / 12.'],
    sanitized };
}
```

`v2/experiments/phone/src/exp6-instagram-lite.ts`:

```ts
// v2/experiments/phone/src/exp6-instagram-lite.ts
// Spec §7.5 experiment 6 (gated): can the Instagram LITE app (the probe side, spec T9) be driven? The chat with the
// BUSINESS account opens in Lite from an ig.me link, its composer is in the accessibility tree and takes setValue, and
// a business reply shows up in Lite's own notification within 10 s (the probe confirms from its notification, §8.4).
import { execOut, sleep, type ExpEnv } from './lib/device';
import { identitiesFromEnv, META_PACKAGES } from './lib/channels';
import { openSession, type Session } from './lib/appium';
import { appVersions, deviceInfo, foregroundPackage } from './lib/info';
import { snapshotRecords, watchFor } from './lib/notif';
import type { Operator } from './lib/prompt';
import { newRunId, runDir, type ExperimentReport } from './lib/report';
import { uiNodes } from './lib/ui';

/** Reads Lite's chat screen once and types the probe text with setValue; always ends the Appium session. */
async function readLiteComposer(s: Session, raw: (name: string, content: string) => Promise<void>, token: string):
  Promise<{ labelled: number; edits: number; back: string }> {
  try {
    const nodes = uiNodes(await s.getPageSource());
    await raw('lite-chat.json', nodes.map((n) => JSON.stringify(n)).join('\n'));
    const labelled = nodes.filter((n) => n.pkg === 'com.instagram.lite' && (n.text !== '' || n.contentDesc !== '')).length;
    const edits = await s.$$('//android.widget.EditText').length;
    let back = '';
    if (edits === 1) {
      const el = s.$('//android.widget.EditText');
      await el.setValue(`${token} çğıİöşü 😀`);
      back = await el.getText();
    }
    return { labelled, edits, back };
  } finally {
    await s.deleteSession();
  }
}

export async function exp6(env: ExpEnv, op: Operator): Promise<ExperimentReport> {
  const ids = identitiesFromEnv();
  const runId = newRunId();
  const startedAt = new Date().toISOString();
  const { raw } = await runDir(env, 'exp6', runId);
  const tokenA = `JEETA-EXP6-${runId}-A`;
  const tokenB = `JEETA-EXP6-${runId}-B`;
  await op.step('Go to the home screen on the phone.');
  const start = await execOut(env, ['am', 'start', '-W', '-a', 'android.intent.action.VIEW', '-d', `https://ig.me/m/${ids.businessIgUser}`, '-p', 'com.instagram.lite'], { marker: 'Status: ok', timeoutMs: 20_000 });
  await sleep(3_000);
  const fg = await foregroundPackage(env);
  const { labelled, edits, back } = await readLiteComposer(await openSession(env), raw, tokenA);
  const businessBefore = await snapshotRecords(env, 'com.instagram', 'com.instagram.android');
  await op.step(edits === 1 ? 'In Instagram Lite tap Send once.' : 'The composer was not found: type and send the message by hand in Lite: ' + tokenA);
  const atBusiness = await watchFor(env, 'com.instagram', 'com.instagram.android', businessBefore, 20_000, (recs) => recs.some((r) => r.lines.some((l) => l.includes(tokenA))));
  const liteBefore = await snapshotRecords(env, 'com.instagram', 'com.instagram.lite');
  await op.step(`Go home. Then in the BUSINESS Instagram app reply to the probe with exactly: ${tokenB} — and press Enter the moment you tap Send.`);
  const atLite = await watchFor(env, 'com.instagram', 'com.instagram.lite', liteBefore, 30_000, (recs) => recs.some((r) => r.lines.some((l) => l.includes(tokenB))));
  const drivable = start.ok && fg === 'com.instagram.lite' && edits === 1 && back === `${tokenA} çğıİöşü 😀` && atLite.foundAtMs !== null && atLite.foundAtMs <= 10_000;
  return {
    experiment: 'exp6', runId, startedAt, finishedAt: new Date().toISOString(), device: await deviceInfo(env), apps: await appVersions(env, META_PACKAGES),
    criteria: [
      { name: 'ig.me opens in Lite', expected: 'Status: ok, foreground com.instagram.lite', observed: `${start.ok ? 'ok' : 'failed'}, ${fg ?? 'unknown'}`, pass: start.ok && fg === 'com.instagram.lite' },
      { name: 'Lite accessibility tree', expected: 'labelled nodes and exactly one EditText', observed: `${labelled} labelled node(s), ${edits} EditText`, pass: labelled > 0 && edits === 1 },
      { name: 'setValue in Lite', expected: 'identical', observed: back === `${tokenA} çğıİöşü 😀` ? 'identical' : 'differs or not run', pass: back === `${tokenA} çğıİöşü 😀` },
      { name: 'business sees the probe message', expected: 'notification with the token', observed: atBusiness.foundAtMs === null ? 'none' : `after ${atBusiness.foundAtMs} ms`, pass: atBusiness.foundAtMs !== null },
      { name: 'reply visible in Lite\'s notification', expected: '≤ 10 s', observed: atLite.foundAtMs === null ? 'none in 30 s' : `${atLite.foundAtMs} ms`, pass: atLite.foundAtMs !== null && atLite.foundAtMs <= 10_000 },
    ],
    decisions: { 'D-IG-LITE-DRIVABLE': drivable ? 'yes' : 'no', 'D-IG-PROBE-APP': drivable ? 'lite' : 'work-profile' },
    notes: ['D-IG-PROBE-APP = work-profile sends plan 12 to its contingency (a work-profile copy of Instagram; if that fails too, a second cheap phone on the same USB hub — spec §7.5 "Prob hesapları").'],
    sanitized: {},
  };
}
```

- [ ] **Step 4: Run it and see it pass**

Run from `v2/`: `pnpm exec tsc -b experiments/phone && pnpm --filter @jeeta/phone-experiments build && pnpm lint && EXP_SERIAL=emulator-5554 EXP_PHONE_HEALTH_URL=http://127.0.0.1:9/health/ready node experiments/phone/dist/run.js exp5 < /dev/null; echo "exit $?"`
Expected: `tsc`, the build and `eslint .` silent; then the risk-acceptance refusal and `exit 1`.

- [ ] **Step 5: Commit**

```bash
git add v2/experiments/phone/src/exp4-whatsapp-link.ts v2/experiments/phone/src/exp5-set-value.ts \
  v2/experiments/phone/src/exp6-instagram-lite.ts v2/experiments/phone/src/run.ts \
  && git commit -m "feat(v2-phone): add experiments 4, 5 and 6 on wa.me, setValue and Instagram Lite"
```

### Task 26: The results file and the owner's experiment runs

**Files:**
- Create: `docs/v2/device-experiments.md`
- Test: `v2/experiments/phone/src/lib/results-file.spec.ts`

**Interfaces:**
- Consumes: the decision keys produced by Tasks 23–25; the blocks `run.js` prints (`toMarkdown`, Task 22).
- Produces: `docs/v2/device-experiments.md` — the decision table (key, experiment, values, what each value decides, the plans that read it, the recorded value) and one section per experiment. Plans 04, 08, 11, 12, 13 and 14 read it (plan 08 Task 20 reads `D-NEWLINE-SENDS-IG`); Tasks 27 and 28 of this plan are gated by two of its keys.

A later plan must not start the work a key decides while its recorded value is `—`. The two keys that gate
contingency tasks of this plan are `D-POWER-ON-AFTER-DRAIN` (Task 27) and `D-IG-PROBE-APP` (Task 28).

- [ ] **Step 1: Write the failing test**

`v2/experiments/phone/src/lib/results-file.spec.ts`:

```ts
// v2/experiments/phone/src/lib/results-file.spec.ts
import { readFileSync } from 'node:fs';
import { join } from 'node:path';

const RESULTS = readFileSync(join(__dirname, '..', '..', '..', '..', '..', 'docs', 'v2', 'device-experiments.md'), 'utf8');
const rows = RESULTS.split('\n').filter((l) => l.startsWith('| `D-'));
const cells = (row: string): string[] => row.split(/(?<!\\)\|/).slice(1, -1).map((c) => c.trim());

describe('docs/v2/device-experiments.md (spec §7.5, PLAN-RULES 17)', () => {
  it('every decision row names its experiment, its values, the plans that read it and a recorded value', () => {
    expect(rows.length).toBeGreaterThanOrEqual(20);
    for (const row of rows) {
      const [key, setBy, values, decides, readBy, recorded] = cells(row);
      expect(key).toMatch(/^`D-[A-Z0-9{},-]+`/);
      expect(setBy).toMatch(/^(exp[1-69]|cap)$/);
      expect(values?.length).toBeGreaterThan(0);
      expect(decides?.length).toBeGreaterThan(0);
      expect(readBy).toMatch(/^plans? \d\d/);
      expect(recorded?.length).toBeGreaterThan(0);
    }
  });
  it('the two keys that gate plan 05 contingency tasks have exactly their two values', () => {
    const row = (key: string): string[] => cells(rows.find((r) => r.startsWith(`| \`${key}\``)) ?? '');
    expect(row('D-IG-PROBE-APP')[2]).toBe('`lite` \\| `work-profile`');
    expect(row('D-POWER-ON-AFTER-DRAIN')[2]).toBe('`auto` \\| `manual`');
  });
  it('holds nothing personal (spec §10.6)', () => {
    expect(RESULTS).not.toMatch(/\+\d{6,}|\b0\d{3} ?\d{3} ?\d{2} ?\d{2}\b|[A-Za-z0-9._%+-]+@[A-Za-z0-9-]+\.[A-Za-z]{2,}/);
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run from `v2/`: `pnpm --filter @jeeta/phone-experiments exec jest --config jest.config.cjs src/lib/results-file.spec.ts`
Expected: FAIL with `ENOENT: no such file or directory, open` … `docs/v2/device-experiments.md`.

- [ ] **Step 3: Create the results file**

`docs/v2/device-experiments.md`:

```markdown
# Device experiments — results (plan 05)

Spec §7.5 "Cihazda doğrulanacaklar", experiments 1–6 and 9, and the 72-hour charge-limit check of spec §12.2
(`cap`); pass criteria from the research notes the spec names.
The scripts are `v2/experiments/phone/` (runbook `v2/docs/runbooks/phone-setup.md` §9). This file is the only place
their results are kept, and later plans read it: a plan whose behaviour depends on a key below takes the branch its
recorded value names.

**Sanitised only** (spec §10.6). The blocks pasted here come from the scripts' sanitiser: notification records and UI
nodes keep their shape (field names, types, lengths), never a phone number, username, message text, contact name,
screenshot or UI dump. Read every block once more before committing it.

## Decision table

`—` = not run yet. A later plan must not start the work a key decides while its value is `—`.

| Key | Set by | Values | What each value decides | Read by | Recorded value |
|---|---|---|---|---|---|
| `D-NOTIF-DUMP-MARKER` | exp1 | the header literal \| `NOT_CONFIRMED` | literal: `NOTIFICATION_DUMP_MARKER` (`services/phone/src/domain/notifications/markers.ts`) stays; `NOT_CONFIRMED`: the reader cannot tell "no messages" from "unreadable" — plan 11 records a Concern before building it | plan 11 | — |
| `D-NOTIF-POLL-1HZ` | exp1 | `yes` \| `no` | `yes`: the 1 s notification poll of spec §9.1; `no`: plan 11 polls at the measured p95 rounded up to 250 ms and records the change of spec §9.1 | plan 11 | — |
| `D-NOTIF-SOURCE` | exp2 | `dumpsys` \| `listener-app` | `dumpsys`: `DumpsysNotificationSource` (contracts §6.5(e)); `listener-app`: the notification-listener app of spec §16 moves into plan 11 | plan 11 | — |
| `D-NOTIF-TEXT-IN-DUMP-WA`, `-IG` | exp2 | `yes` \| `no` | where the parser reads the text: `android.messages` (yes) or only `android.text` (no) | plan 11 | — |
| `D-NOTIF-TIME-IN-DUMP-WA`, `-IG` | exp2 | `yes` \| `no` | `yes`: matching uses the message time from the notification; `no`: only the screen's minute label | plan 11 | — |
| `D-NOTIF-STABLE-ID-WA`, `-IG` | exp2 | `shortcut` \| `tag` \| `key` \| `none` | the field that becomes `threads.conversationKey` (`keySource`); `none`: every thread starts `THREAD_KEY`-weak and is read on screen | plans 11, 12, 13 | — |
| `D-NOTIF-LONG-TEXT-CHARS-WA`, `-IG` | exp2 | a number | ≥ 1,024 and < the sent length: the 1,024-character truncation rule of spec §7.5 holds; a smaller number lowers it (Contract change by plan 11) | plan 11 | — |
| `D-NOTIF-GROUP-FLAG-WA` | exp2 | `isGroupConversation` \| `not-marked` | `not-marked`: group threads are recognised by the title rule only | plan 13 | — |
| `D-NOTIF-{EDIT,DELETE,REACTION,MISSED-CALL,VOICE-NOTE}-{WA,IG}`, `D-NOTIF-GROUP-WA` | exp2 | `record` \| `no-record` | which non-message kinds reach the reader (kind rules of contracts §6.5(e) "Inbound") | plans 11, 12, 13 | — |
| `D-NOTIF-FILTER-SUBSTRING` | exp2 | `yes` \| `not-observed` | `yes`: `dumpsys notification p <family>` matches by prefix, so one poll per family (`NOTIFICATION_PACKAGE_FAMILIES`) | plan 11 | — |
| `D-OPEN-CHAT-NOTIFIES-WA`, `-IG` | exp3 | `yes` \| `no` | `no`: a message arriving while a flow has the chat open is read by the flow's `FINAL_READ`, not by the reader | plans 12, 13 | — |
| `D-MUTED-CHAT-NOTIFIES-WA`, `-IG` | exp3 | `yes` \| `no` | `no`: a muted business chat is invisible to the reader — `phone.app` treats BUSINESS `muted` as down (already the rule) | plans 12, 13 | — |
| `D-WA-LINK-OPENS-BUSINESS` | exp4 | `yes` \| `no` | `no`: the WhatsApp flow cannot prove the recipient by `wa.me` — plan 13 stops and records a Concern | plan 13 | — |
| `D-WA-LINK-TEXT-EXACT` | exp4 | `yes` \| `no` | `no`: the WhatsApp text is typed by `setValue` after `TAP_INTENDED` (the Instagram order of steps 4/7) | plan 13 | — |
| `D-WA-SEND-ONE-TAP` | exp4 | `yes` \| `no` | `no`: the WhatsApp flow needs a second confirmation tap (driver data) | plan 13 | — |
| `D-SETVALUE-EXACT-WA`, `-IG` | exp5 | `yes` \| `no` | `no`: that app types through ADBKeyboard `ADB_INPUT_B64` on both backends | plans 12, 13 | — |
| `D-SETVALUE-ENABLES-SEND-WA`, `-IG` | exp5 | `yes` \| `no` \| `unclear` | `no`: the flow adds one key event after `setValue` before the Send button counts as enabled | plans 12, 13 | — |
| `D-MAX-TEXT-WA`, `-IG` | exp5 | a number | below the registry `maxTextLength` (WhatsApp 4,096, Instagram 1,000; contracts §4.1): lowered by a Contract change | plans 12, 13 | — |
| `D-NEWLINE-SENDS-IG` | exp5 | `yes` \| `no` \| `not-run` | `yes`: Instagram texts with a newline are refused up front as `FAILED{false, TEXT_FIDELITY}` (contracts §4.3, acceptance gate 9 of §6.5(c)); plan 08's contingency Task 20 makes the agent's Instagram replies one paragraph on a single line (contracts D335) | plans 08, 12 | — |
| `D-IG-LITE-DRIVABLE` | exp6 | `yes` \| `no` | see `D-IG-PROBE-APP` | plan 12 | — |
| `D-IG-PROBE-APP` | exp6 | `lite` \| `work-profile` | `lite`: the Instagram probe runs in `com.instagram.lite`; `work-profile`: plan 05's contingency task (doctor `apps-installed`) runs, and plan 12 drives `com.instagram.android` in managed profile 10 (or, if that fails too, a second phone) | plans 05, 12 | — |
| `D-CHARGE-CAP-HOLDS` | cap | `yes` \| `no` \| `unread` | `no`: the 80 % limit does not hold on this model (spec §12.2, R5) — the owner answers the attestation `charge-limit-80` with `no` and plan 14 decides between another model and a timed power switch | plan 14 | — |
| `D-CAP-BATTERY-STATUS` | cap | `not-charging` \| `charging` \| `full` \| `discharging` \| `unknown` \| `unread` | what `dumpsys battery` reports while plugged at the limit; with `D-CAP-MIN-LEVEL` it checks `CHARGE_CAP_GUARD_PCT` = 78 of contracts C6 (`monitor.not-charging` must stay quiet at the limit) | plan 14 | — |
| `D-CAP-MIN-LEVEL` | cap | a number \| `unread` | the lowest level seen plugged at the limit after the first day; below 78 → `CHARGE_CAP_GUARD_PCT` becomes that number minus 2 (alert tuning) | plan 14 | — |
| `D-ADB-AUTH-AFTER-REBOOT` | cap | `kept` \| `lost` \| `no-boot` | `lost`: this machine's key does not survive a restart — redo runbook §1 step 3 and §4 ("Always allow"); plan 14's ladder sends `unauthorized` to a human (spec §9.5) | plan 14 | — |
| `D-ADB-AUTH-72H` | cap | `kept` \| `lost` | `lost`: the authorisation timeout is still on (doctor `adb-auth-persistent`); plan 14's 8-day soak repeats it (spec §15.2) | plan 14 | — |
| `D-POWER-ON-AFTER-DRAIN` | exp9 | `auto` \| `manual` | `auto`: nothing to do; `manual`: plan 05's contingency task (`phone.device` detail `DRAINED_POWER_ON_BY_HAND`) runs, and the board says "telefon kapalı — elle açılmalı" (spec §12.3) | plans 05, 04 | — |

## Experiment 1 — notification poll at 1 Hz (no Meta app)

Question (spec §7.5 #1): duration of one `dumpsys notification --noredact p <package>` per second (p95 ≤ 400 ms) and
its side effects. Results: —

## Experiment 2 — fields of the notification dump (after the risk acceptance)

Question (spec §7.5 #2): which fields hold the message text, its time and a stable conversation id; how an edit, a
delete, a reaction, a missed call, a voice note and a group message look. Results: —

## Experiment 3 — open chat and muted chat (after the risk acceptance)

Question (spec §7.5 #3): is a notification posted while the business chat is open on screen, and while it is muted?
Results: —

## Experiment 4 — `wa.me` link into WhatsApp Business (after the risk acceptance)

Question (spec §7.5 #4): does `am start -W … -d https://wa.me/<digits>?text=… -p com.whatsapp.w4b` open the business
app with Turkish + emoji text byte-identical in the compose field? Results: —

## Experiment 5 — `setValue` and the longest text (after the risk acceptance)

Question (spec §7.5 #5): does Appium `setValue` enable Send, and what is the longest text each compose field keeps?
Results: —

## Experiment 6 — Instagram Lite drivability (after the risk acceptance)

Question (spec §7.5 #6): can the probe Instagram account be driven in Instagram Lite? Results: —

## Charge-limit check `cap` — 72 hours plugged in (no Meta app)

Question (spec §12.2, §15.2): does the 80 % limit hold on this model, what does Android report at the limit, and does
the machine's USB authorisation survive a restart and 72 hours? Results: —

## Experiment 9 — power-on after a full drain (no Meta app)

Question (spec §7.5 #9): does the phone switch itself on when power returns after the battery ran empty?
Results: —
```

- [ ] **Step 4: Run it and see it pass**

Run from `v2/`: `pnpm --filter @jeeta/phone-experiments exec jest --config jest.config.cjs src/lib/results-file.spec.ts`
Expected: `Tests: 3 passed, 3 total`.

- [ ] **Step 5: Commit the template**

```bash
git add docs/v2/device-experiments.md v2/experiments/phone/src/lib/results-file.spec.ts \
  && git commit -m "feat(v2-phone): add the device-experiment results file and its decision table"
```

- [ ] **Step 6: The owner runs the experiments on the real phone (manual; needs the phone and, for 2–6, the risk acceptance)**

Only the owner can do this: it needs the purchased phone, the two numbers and the four logged-in apps. On the
machine, after runbook §1–§8 (runbook §9 has the exact commands):

1. `exp1` (≈ 11 min). Paste its block under "Experiment 1", copy `D-NOTIF-DUMP-MARKER` and `D-NOTIF-POLL-1HZ` into the
   "Recorded value" column, swipe away the eleven `Exp1` notifications.
2. Record the risk acceptance in the console (runbook §7). If the owner defers it, skip step 3: experiments 2–6 move to
   the start of plan 11 and M1 completes without them (spec §7.5 "Kim, ne zaman").
3. `exp2` with the four `EXP_*` identity variables set for that run; then `exp3` (a second device logged in as the
   PROBE accounts); `exp4`; `exp5` (and once more with `--newline`); `exp6`. Paste each block and fill its keys.
4. `cap` (72 h, plugged in, the 80 % limit on; gate-free, so it also runs when the acceptance is deferred). Paste its
   block under "Charge-limit check" and fill its five keys.
5. `exp9` last, with the phone unplugged until it is empty, then on power for up to an hour.
6. Read the whole file once more for anything personal, delete the raw captures
   (`sudo rm -rf /var/lib/jeeta-phone/experiments/*/raw`), then from `v2/`:
   `pnpm --filter @jeeta/phone-experiments exec jest --config jest.config.cjs src/lib/results-file.spec.ts`
   (expected `Tests: 3 passed, 3 total`) and commit:

```bash
git add docs/v2/device-experiments.md && git commit -m "feat(v2-phone): record the results of device experiments 1-6 and 9"
```

7. If `D-POWER-ON-AFTER-DRAIN` is `manual`, run Task 27. If `D-IG-PROBE-APP` is `work-profile`, run Task 28.

### Task 27: Contingency — the phone does not switch itself on after a full drain

**Runs only when `docs/v2/device-experiments.md` records `D-POWER-ON-AFTER-DRAIN`: `manual`.** With `auto` this task
is skipped: an emptied phone comes back by itself when power returns and `phone.device` keeps reporting `NOT_LISTED`
until then.

**Files:**
- Modify: `v2/services/phone/src/domain/health/phone-evaluators.ts`, `v2/services/phone/src/composition/checks.ts`, `docs/v2/contracts.md`
- Test: `v2/services/phone/src/domain/health/phone-evaluators.spec.ts`

**Interfaces:**
- Consumes: `DeviceSnapshot.battery` (Task 12: the last reading is kept after the device vanishes); `evaluateDevice` (Task 5); `definePhoneChecks` (Task 15).
- Produces: `DRAINED_BATTERY_PCT = 3`; `DeviceCheckInput.lastBatteryPct: number | null`; `phone.device:<dev>` detail `DRAINED_POWER_ON_BY_HAND` (state `down`) when the device is `absent` and its last battery reading was ≤ 3 %.

Spec §12.3: "açılmıyorsa pano 'telefon kapalı — elle açılmalı' der". The phone service cannot see a switched-off
phone; it can see that the phone vanished with an empty battery, which after `manual` means a person must press the
power button. The console (plan 04) maps the detail to that text.

- [ ] **Step 1: Write the failing test**

Apply from the repository root:

```bash
git apply <<'EOF2'
--- a/v2/services/phone/src/domain/health/phone-evaluators.spec.ts
+++ b/v2/services/phone/src/domain/health/phone-evaluators.spec.ts
@@ -5,7 +5,7 @@
 } from './phone-evaluators';
 
 const device = (over: Partial<Parameters<typeof evaluateDevice>[0]>) => evaluateDevice({
-  trackerConnected: true, state: 'ready', reason: null, adbRoundTripMs: 30, screenOn: false, connectivity: 'wifi', foregroundPackage: null, ...over,
+  trackerConnected: true, state: 'ready', reason: null, adbRoundTripMs: 30, screenOn: false, connectivity: 'wifi', foregroundPackage: null, lastBatteryPct: 64, ...over,
 });
 
 describe('phone heartbeat evaluators (contracts §6.5(f))', () => {
@@ -29,6 +29,13 @@
     expect(device({ trackerConnected: false }).state).toBe('unknown');
     expect(device({}).metrics).toEqual({ 'device.state': 'ready', adbRoundTripMs: 30, screenOn: false, connectivity: 'wifi', foregroundPackage: null });
   });
+  it('a phone that vanished drained must be switched on by hand (experiment 9: D-POWER-ON-AFTER-DRAIN = manual)', () => {
+    expect(device({ state: 'absent', reason: 'NOT_LISTED', lastBatteryPct: 2 })).toMatchObject({ state: 'down', detail: 'DRAINED_POWER_ON_BY_HAND' });
+    expect(device({ state: 'absent', reason: 'NOT_LISTED', lastBatteryPct: 3 }).detail).toBe('DRAINED_POWER_ON_BY_HAND');
+    expect(device({ state: 'absent', reason: 'NOT_LISTED', lastBatteryPct: 4 }).detail).toBe('NOT_LISTED');
+    expect(device({ state: 'absent', reason: 'NOT_LISTED', lastBatteryPct: null }).detail).toBe('NOT_LISTED');
+    expect(device({ state: 'offline', reason: 'OFFLINE', lastBatteryPct: 1 }).detail).toBe('OFFLINE');
+  });
   it('battery and charging are informational (never down) and carry the metric keys the monitor grades', () => {
     expect(evaluateBattery({ pct: 25, charging: false, tempC: 41, thermalStatus: 'severe', plugged: true })).toEqual({
       state: 'up', detail: null,
EOF2
```

- [ ] **Step 2: Run it and see it fail**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/domain/health`
Expected: FAIL in "a phone that vanished drained must be switched on by hand": the received `detail` is `NOT_LISTED`, not `DRAINED_POWER_ON_BY_HAND`.

- [ ] **Step 3: Implement**

Apply from the repository root:

```bash
git apply <<'EOF2'
--- a/v2/services/phone/src/domain/health/phone-evaluators.ts
+++ b/v2/services/phone/src/domain/health/phone-evaluators.ts
@@ -37,7 +37,12 @@
   screenOn: boolean | null;
   connectivity: string;
   foregroundPackage: string | null;
+  /** The last battery level read before the device vanished (null = never read). */
+  lastBatteryPct: number | null;
 }
+/** Experiment 9 recorded D-POWER-ON-AFTER-DRAIN = manual: a phone that vanished at or below this level is switched off
+ *  and does not come back by itself when power returns (spec §12.3 "telefon kapalı — elle açılmalı"). */
+export const DRAINED_BATTERY_PCT = 3;
 /** phone.device:<dev>: down at once for absent | unauthorized | offline (single sample, spec §9.3; the P1s are the
  *  monitor's derived checks, D234); unknown while the adb device tracker is disconnected (the state is not observed). */
 export function evaluateDevice(d: DeviceCheckInput): CheckVerdict {
@@ -46,6 +51,9 @@
     foregroundPackage: d.foregroundPackage,
   };
   if (!d.trackerConnected) return { state: 'unknown', detail: 'ADB_TRACKER_DISCONNECTED', metrics };
+  if (d.state === 'absent' && d.lastBatteryPct !== null && d.lastBatteryPct <= DRAINED_BATTERY_PCT) {
+    return { state: 'down', detail: 'DRAINED_POWER_ON_BY_HAND', metrics };
+  }
   const down = d.state === 'absent' || d.state === 'unauthorized' || d.state === 'offline';
   return { state: down ? 'down' : 'up', detail: d.reason, metrics };
 }
--- a/v2/services/phone/src/composition/checks.ts
+++ b/v2/services/phone/src/composition/checks.ts
@@ -88,7 +88,7 @@
           if (!s) return { state: 'unknown', detail: 'NO_DEVICE', metrics: {}, ref };
           return asEvaluation(evaluateDevice({
             trackerConnected: s.trackerConnected, state: s.state, reason: s.stateReason, adbRoundTripMs: s.adbRoundTripMs,
-            screenOn: s.screenOn, connectivity: s.connectivity, foregroundPackage: s.foregroundPackage,
+            screenOn: s.screenOn, connectivity: s.connectivity, foregroundPackage: s.foregroundPackage, lastBatteryPct: s.battery?.pct ?? null,
           }), ref);
         },
       });
EOF2
```

In `docs/v2/contracts.md` §6.5(f), row `phone.device:<dev>`, append to the "down when" cell: `; detail
DRAINED_POWER_ON_BY_HAND when absent with a last battery reading ≤ 3 % (plan 05 experiment 9 = manual; the console
shows "telefon kapalı — elle açılmalı", spec §12.3)`.

- [ ] **Step 4: Run it and see it pass**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/domain/health && pnpm exec tsc -b services/phone && pnpm --filter @jeeta/phone exec jest --config jest.contract.config.cjs test/component`
Expected: `Tests: 7 passed, 7 total`; `tsc -b` silent; the component test `Tests: 7 passed, 7 total`.

- [ ] **Step 5: Commit**

```bash
git add v2/services/phone/src/domain/health v2/services/phone/src/composition/checks.ts docs/v2/contracts.md \
  && git commit -m "feat(v2-phone): say when a drained phone must be switched on by hand"
```

### Task 28: Contingency — the Instagram probe runs in a work profile

**Runs only when `docs/v2/device-experiments.md` records `D-IG-PROBE-APP`: `work-profile`** (experiment 6 found
Instagram Lite not drivable). With `lite` this task is skipped.

**Files:**
- Modify: `v2/services/phone/src/domain/doctor/doctor-checks.ts`, `v2/docs/runbooks/phone-setup.md`, `docs/v2/contracts.md`
- Test: `v2/services/phone/src/domain/doctor/doctor-checks.spec.ts`, `v2/services/phone/src/application/use-cases/run-doctor.use-case.spec.ts`

**Interfaces:**
- Consumes: `ADB_DOCTOR_CHECKS` (Task 7), `RunDoctorUseCase` (Task 13).
- Produces: the doctor item `apps-installed` reads `pm list packages --user 0`, `pm list users` and `dumpsys package com.instagram.android`, and expects `com.whatsapp.w4b`, `com.whatsapp`, `com.instagram.android` in user 0 and `com.instagram.android` installed in a managed work profile (a `UserInfo{<id>:<name>:<hex flags>}` line with `FLAG_MANAGED_PROFILE` 0x20, and a `User <id>: … installed=true` line in the package dump).

Spec §7.5 "Prob hesapları": if Lite cannot be driven, the probe Instagram account runs in a work-profile copy of
Instagram (or, failing that, a second cheap phone). Plan 12 owns the driver and the `PHONE_PACKAGES` /
`PACKAGE_PROFILE` change; this task keeps plan 05's `doctor` truthful about what is installed. The formats were
checked on the Android 14 emulator: `pm create-user --profileOf 0 --managed Work` → `Success: created user id <n>`;
`pm list users` → `UserInfo{<n>:Work:1020}`; `pm install-existing --user <n> <pkg>` → `Package <pkg> installed for
user: <n>`; `am start-user <n>` → `Success: user started`; `dumpsys package <pkg>` → one `User <id>: ceDataInode=…
installed=true …` line per user. The id is not fixed (a removed profile's id is not reused), so the check finds it.

- [ ] **Step 1: Write the failing tests**

Apply from the repository root:

```bash
git apply <<'EOF2'
--- a/v2/services/phone/src/domain/doctor/doctor-checks.spec.ts
+++ b/v2/services/phone/src/domain/doctor/doctor-checks.spec.ts
@@ -39,10 +39,16 @@
     expect(check('locale-en').evaluate(['']).observed).toBe('(unset)');
     expect(check('locale-en').evaluate(['tr-TR']).ok).toBe(false);
   });
-  it('apps-installed names the missing packages', () => {
-    const all = 'package:com.whatsapp.w4b\npackage:com.whatsapp\npackage:com.instagram.android\npackage:com.instagram.lite\npackage:com.android.settings';
-    expect(check('apps-installed').evaluate([all])).toEqual({ ok: true, observed: 'all four' });
-    expect(check('apps-installed').evaluate(['package:com.whatsapp\npackage:com.whatsapp.w4b'])).toEqual({ ok: false, observed: 'missing com.instagram.android,com.instagram.lite' });
+  it('apps-installed: the Instagram probe is com.instagram.android in the managed work profile (experiment 6 = work-profile)', () => {
+    const main = 'package:com.whatsapp.w4b\npackage:com.whatsapp\npackage:com.instagram.android\npackage:com.android.settings';
+    const users = 'Users:\n\tUserInfo{0:Owner:4c13} running\n\tUserInfo{12:Work:1020} running';
+    const installedIn = (ids: number[]): string => `Packages:\n${ids.map((id) => `    User ${id}: ceDataInode=1 installed=true hidden=false`).join('\n')}\n    User 99: ceDataInode=0 installed=false hidden=false\n`;
+    expect(check('apps-installed').evaluate([main, users, installedIn([0, 12])])).toEqual({ ok: true, observed: 'all four' });
+    expect(check('apps-installed').evaluate([main, users, installedIn([0])])).toEqual({ ok: false, observed: 'missing com.instagram.android in the work profile' });
+    expect(check('apps-installed').evaluate([main, 'Users:\n\tUserInfo{0:Owner:4c13} running\n\tUserInfo{13:Guest:404}', installedIn([0, 13])]))
+      .toEqual({ ok: false, observed: 'missing managed work profile' });
+    expect(check('apps-installed').evaluate(['package:com.whatsapp', users, installedIn([0, 12])]))
+      .toEqual({ ok: false, observed: 'missing com.whatsapp.w4b,com.instagram.android' });
   });
   it('ADBKeyboard must be enabled and not the default keyboard', () => {
     expect(check('adbkeyboard-ready').evaluate([`com.example.ime/.Latin\n${ADBKEYBOARD_IME}`, 'com.example.ime/.Latin']).ok).toBe(true);
--- a/v2/services/phone/src/application/use-cases/run-doctor.use-case.spec.ts
+++ b/v2/services/phone/src/application/use-cases/run-doctor.use-case.spec.ts
@@ -15,7 +15,9 @@
   'settings get global stay_on_while_plugged_in': '0', 'settings get global window_animation_scale': '0',
   'settings get global transition_animation_scale': '0', 'settings get global animator_duration_scale': '0',
   'settings get global heads_up_notifications_enabled': '0',
-  'pm list packages --user 0': 'package:com.whatsapp.w4b\npackage:com.whatsapp\npackage:com.instagram.android\npackage:com.instagram.lite',
+  'pm list packages --user 0': 'package:com.whatsapp.w4b\npackage:com.whatsapp\npackage:com.instagram.android',
+  'pm list users': 'Users:\n\tUserInfo{0:Owner:4c13} running\n\tUserInfo{10:Work:1020} running',
+  'dumpsys package com.instagram.android': 'Packages:\n    User 0: ceDataInode=1 installed=true hidden=false\n    User 10: ceDataInode=2 installed=true hidden=false\n',
   'ime list -s': `com.example.ime/.Latin\n${ADBKEYBOARD_IME}`, 'settings get secure default_input_method': 'com.example.ime/.Latin',
   'dumpsys notification p com.whatsapp.w4b': 'Current Notification Manager state:\n  AppSettings: com.whatsapp.w4b (10123) importance=DEFAULT userSet=true\n',
   'dumpsys notification p com.instagram.android': 'Current Notification Manager state:\n  AppSettings: com.instagram.android (10124) importance=DEFAULT userSet=true\n',
EOF2
```

- [ ] **Step 2: Run them and see them fail**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/domain/doctor src/application/use-cases/run-doctor.use-case.spec.ts`
Expected: FAIL in "apps-installed: the Instagram probe is com.instagram.android in the managed work profile" (received `missing com.instagram.lite`) and in "a correctly set up phone has no drift; never-asked attested items are due".

- [ ] **Step 3: Implement**

Apply from the repository root:

```bash
git apply <<'EOF2'
--- a/v2/services/phone/src/domain/doctor/doctor-checks.ts
+++ b/v2/services/phone/src/domain/doctor/doctor-checks.ts
@@ -1,11 +1,13 @@
 // v2/services/phone/src/domain/doctor/doctor-checks.ts
-import { PHONE_PACKAGES } from '@jeeta/contracts';
-
 /** contracts §6.5(i) DOCTOR_CHECKS (spec §12.3, §10.5) as data. Every `reads` entry is a read-only argv (first
  *  word in READ_ONLY_ADB_COMMANDS, so it runs without a lease guard); every `fixes` entry mutates the device. */
 export const ADBKEYBOARD_IME = 'com.android.adbkeyboard/.AdbIME';
 export const BUSINESS_PACKAGES = ['com.whatsapp.w4b', 'com.instagram.android'] as const;
 export const ADB_SERVER_PORT = 5037;
+/** Contingency of experiment 6 (D-IG-PROBE-APP = work-profile): UserInfo flag FLAG_MANAGED_PROFILE (0x20) marks the
+ *  managed work profile in `pm list users`; its id is whatever Android gave it (10 on a fresh phone, higher later). */
+const FLAG_MANAGED_PROFILE = 0x20;
+const MAIN_USER_PACKAGES = ['com.whatsapp.w4b', 'com.whatsapp', 'com.instagram.android'] as const;
 export const NFT_RULE_PATH = '/etc/nftables.d/jeeta-phone.nft';
 export const FIREWALL_UNIT = 'jeeta-phone-firewall.service';
 
@@ -71,11 +73,21 @@
   },
   setting('heads-up-off', 'global', 'heads_up_notifications_enabled', '0'),
   {
-    id: 'apps-installed', expected: `installed: ${PHONE_PACKAGES.join(', ')}`,
-    reads: [['pm', 'list', 'packages', '--user', '0']],
-    evaluate: ([listing = '']) => {
-      const installed = new Set(listing.split('\n').map((l) => l.trim()).filter((l) => l.startsWith('package:')).map((l) => l.slice(8)));
-      const missing = PHONE_PACKAGES.filter((p) => !installed.has(p));
+    // Experiment 6 recorded D-IG-PROBE-APP = work-profile: the Instagram PROBE account runs in a copy of
+    // com.instagram.android inside the managed work profile instead of com.instagram.lite (spec §7.5 "Prob hesapları").
+    // `dumpsys package <pkg>` prints one "User <id>: … installed=true|false …" line per Android user.
+    id: 'apps-installed',
+    expected: `user 0: ${MAIN_USER_PACKAGES.join(', ')}; managed work profile: com.instagram.android`,
+    reads: [['pm', 'list', 'packages', '--user', '0'], ['pm', 'list', 'users'], ['dumpsys', 'package', 'com.instagram.android']],
+    evaluate: ([main = '', users = '', instagram = '']) => {
+      const inMain = new Set(main.split('\n').map((l) => l.trim()).filter((l) => l.startsWith('package:')).map((l) => l.slice(8)));
+      const profiles = [...users.matchAll(/UserInfo\{(\d+):[^:}]*:([0-9a-f]+)\}/g)]
+        .filter((m) => (parseInt(m[2] ?? '0', 16) & FLAG_MANAGED_PROFILE) !== 0).map((m) => m[1] ?? '');
+      const missing: string[] = MAIN_USER_PACKAGES.filter((p) => !inMain.has(p));
+      if (profiles.length === 0) missing.push('managed work profile');
+      else if (!profiles.some((id) => new RegExp(`^\\s*User ${id}: .*\\binstalled=true\\b`, 'm').test(instagram))) {
+        missing.push('com.instagram.android in the work profile');
+      }
       return { ok: missing.length === 0, observed: missing.length === 0 ? 'all four' : `missing ${missing.join(',')}` };
     },
     fixes: [],
EOF2
```

In `v2/docs/runbooks/phone-setup.md` §1 replace step 9 by:

````markdown
9. From Play install **WhatsApp Business**, **WhatsApp** and **Instagram**; sign in: the business number in WhatsApp
   Business, the probe number in WhatsApp, the business account in Instagram. Then create the managed work profile,
   copy Instagram into it, start it, and sign in there with the probe account — `apps-installed`:
   ```bash
   P=$(sudo -u jeeta-phone /opt/jeeta-phone/android-sdk/platform-tools/adb -L tcp:127.0.0.1:5037 exec-out pm create-user --profileOf 0 --managed Work | grep -o '[0-9]*$')
   sudo -u jeeta-phone /opt/jeeta-phone/android-sdk/platform-tools/adb -L tcp:127.0.0.1:5037 exec-out pm install-existing --user "$P" com.instagram.android
   sudo -u jeeta-phone /opt/jeeta-phone/android-sdk/platform-tools/adb -L tcp:127.0.0.1:5037 exec-out am start-user "$P"
   ```
   Expected: `Package com.instagram.android installed for user: <n>` and `Success: user started`.
````

(These three are one-time manual set-up commands typed by the owner, not product calls; `doctor` reads the result.)

In `docs/v2/contracts.md` §6.5(i) `DOCTOR_CHECKS`, row `apps-installed`, replace the cells
`` `pm list packages --user <n>` | the four `PHONE_PACKAGES` `` by
`` `pm list packages --user 0`; `pm list users`; `dumpsys package com.instagram.android` | `com.whatsapp.w4b`, `com.whatsapp`, `com.instagram.android` in user 0, and `com.instagram.android` installed in the managed work profile (`FLAG_MANAGED_PROFILE`; plan 05 Task 28, experiment 6 = `work-profile`) ``
(the `PHONE_PACKAGES` / `PACKAGE_PROFILE` change itself is plan 12's).

- [ ] **Step 4: Run them and see them pass**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/domain/doctor src/application/use-cases/run-doctor.use-case.spec.ts test/deploy/runbook.spec.ts`
Expected: `Tests: 18 passed, 18 total`.

On the machine the owner checks `sudo -u jeeta-phone jeeta-phone doctor` prints `OK` for `apps-installed` (observed `all four`). If the
phone refuses to create a managed profile without a device-policy app, record that in
`docs/v2/device-experiments.md` under experiment 6 and take plan 12's second-phone branch instead; then revert this
task (`git revert`).

- [ ] **Step 5: Commit**

```bash
git add v2/services/phone/src/domain/doctor v2/services/phone/src/application/use-cases/run-doctor.use-case.spec.ts \
  v2/docs/runbooks/phone-setup.md docs/v2/contracts.md && git commit -m "feat(v2-phone): check the Instagram probe in the managed work profile"
```

### Task 29: Verification — the plan's goal end to end

**Files:**
- None created. This task runs the gates and the owner's checks and records the outcome in the pull request.

**Interfaces:**
- Consumes: everything of Tasks 1–26 (and 27 / 28 when their condition held).
- Produces: a green branch `feat/v2-05-phone-liveness-device-experiments` and the M1 evidence for the phone.

- [ ] **Step 1: Clean install and the workspace gates**

Run from `v2/`:

```bash
pnpm install --frozen-lockfile && pnpm generate && pnpm check:catalog && pnpm build && pnpm typecheck && pnpm lint && pnpm arch && pnpm arch:test
```

Expected: `Lockfile is up to date`; `catalog check OK (…)`; build, type-check and `eslint .` silent;
`✔ no dependency violations found`; the architecture lane passes including `phone-adb-calls.arch.spec.ts`
(`Tests: 6 passed` for that file) and plan 01c's detectors (single import sites, migration pairs, env parity with
`deploy/env/phone.env.example`, test data).

- [ ] **Step 2: Unit lanes**

Run from `v2/`: `pnpm --filter @jeeta/phone test && pnpm --filter @jeeta/phone-experiments test`
Expected: `Test Suites: 25 passed, 25 total` / `Tests: 109 passed, 109 total` for the phone, then
`Test Suites: 6 passed, 6 total` / `Tests: 12 passed, 12 total` for the experiments. (After Task 27: 110 phone tests.)

- [ ] **Step 3: Contract and component lane (Docker: PostgreSQL 16.15, NATS 2.15)**

Run from `v2/`: `pnpm --filter @jeeta/phone test:contract`
Expected: `Test Suites: 4 passed, 4 total` / `Tests: 19 passed, 19 total` — the two repository suites `[memory]` +
`[postgres]` (8), the NATS permissions (4), and the component test (7): no signal handler installed by `start()`, every plan-05 check on the heartbeat, a pulled
USB cable red at the next evaluation and written as `phone.device-state-changed`, `v2.phone.q.devices` answered, the
risk acceptance read within one poll, a dead adb server red after three seconds, and shutdown within the phone budget.

- [ ] **Step 4: Migration round trip**

Run the Task 2 Step 4 block again from `v2/services/phone`.
Expected: `383`, `No pending migrations to apply.`, `0`, `second down: no-op`, `383`, `catalog identical`,
`devices_mode_check`, `parity OK`, `round trip OK for phone`.

- [ ] **Step 5: Emulator lane**

Locally (Task 18 Step 4) or in CI: the `v2-ci / emulator` job (the job `emulator` of `.github/workflows/v2-ci.yml`,
shown by GitHub as `v2 CI / emulator`) is green on the branch and ran its device steps.
Expected: `Tests: 8 passed, 8 total`.

- [ ] **Step 6: Scope and hygiene checks**

Run from the repository root:

```bash
grep -rnE "['\"](uiautomator|input|screencap)['\"]|from ['\"]webdriverio['\"]" v2/services/phone/src --include='*.ts' --exclude='*.spec.ts'; echo "ui-automation hits: $?"
git status --short desktop/ backend/ frontend/ | wc -l
git log --format=%B main..HEAD | grep -ciE 'co-authored|generated with|claude|anthropic'
git diff --stat main..HEAD -- docs/v2/device-experiments.md v2/docs/runbooks/phone-setup.md | tail -1
```

Expected: no line before `ui-automation hits: 1` (grep found nothing — no UI automation in product code);
`0` (v1 untouched); `0` (no AI trailer or marker in any commit); a stat line naming both documents.

- [ ] **Step 7: The owner's checks on the machine (manual — needs the real phone)**

On the machine, from the merged branch, the owner follows `v2/docs/runbooks/phone-setup.md`:

1. §2 install: last line `install-phone-host: OK (node v24.21.0, platform-tools 37.0.1, appium 3.8.0, uiautomator2 8.7.0)`.
2. §5 release: `curl -fsS http://127.0.0.1:4130/health/ready` shows `phone.db` and `phone.adb-server` `up` and
   `phone.control` `NOT_ACCEPTED` (or `ACCEPTED` after §7).
3. §6 `sudo -u jeeta-phone jeeta-phone doctor` exits 0 after the attested questions.
4. §8 the six manual checks: USB pull red ≤ 3 s at the monitor / ≤ 6 s in the console, `phone.device` `up` again
   ≤ 3 s after re-plugging (the board green after 30 good samples, spec §9.3); `SIGKILL` of `jeeta-adb` restarts it after
   `RestartSec=2`, `systemdRestarts.adb` grows by one and the device returns to `ready`; the sandbox properties;
   Appium refused for other users; adb on loopback only; the state directories and the evidence directory `700 jeeta-phone`.
5. `docs/v2/device-experiments.md` holds the results of experiments 1 and 9 and of the charge-limit check `cap` (and
   2–6 once the risk acceptance is recorded), every "Recorded value" filled, the raw captures deleted.

- [ ] **Step 8: Open the pull request**

```bash
git push -u origin feat/v2-05-phone-liveness-device-experiments
gh pr create --base main --title "v2 phone: liveness, doctor and device experiments (plan 05)" \
  --body "Plan 05: host units, phone service liveness (heartbeat + health), doctor, set-up runbook, device experiments 1-6 and 9 with sanitised results."
```

Expected: the PR URL; CI green (type-check, lint, architecture, unit, contract, migration round trip, emulator).

**Deliberately not in this plan:**

- The notification reader (`DumpsysNotificationSource`, `phone.notif-poll`), sweeps, threads, observations and the
  reconciler — plan 11.
- Intents, the device lease, flows, the Send-tap boundary, `UiDriver` (Appium and raw-adb), ADBKeyboard use, the UI
  dump parser (`desktop/src/ui-dump.ts` lift), evidence capture — plans 11–13.
- Commands `im-send`, `cancel-send`, `sync-thread`, `probe-send`, `device-recover`, `set-mode`, `manual-input`,
  `validate-app-version`, `accept-message-request` and queries `accounts`, `screen`, `journal`, `evidence`,
  `send-status`, `probe-observe` — plan 11 (and 12, 13 for the app-specific parts).
- App accounts and the CLI `account add|remove|list|automation-texts`, `phone.app`, `phone.app-version`,
  `phone.channel`, `phone.probe-marker`, `phone.ui-automation`, `phone.ui-roundtrip`, `phone.lease`, `phone.intents`,
  `phone.inbound-forward`, `phone.security-dialog`, `phone.unknown-dialog`, `phone.evidence-store`, `phone.jobs`
  (no job queue yet) — plans 11–13.
- The recovery ladder (`phone.recover`, `HostUnits.restart` use, `UsbControl`, uhubctl, `USB_REAUTHORIZE`) and the
  power-outage drill — plan 14.
- The monitor's derived checks (`monitor.device-lost`, `monitor.device-unauthorized`, `monitor.battery-low`,
  `monitor.battery-hot`, `monitor.not-charging`) — plan 03; the console's phone screens and texts — plans 04 and 11.
- `update.sh`, the signed CI image of the phone and the off-site secret package — plan 10.
- Experiments 7 (canary) and 8 (fallback drill) — plans 12–13 and 11.
- The 8-day half of the adb-authorisation check, the reboot recovery with probe messages (research android-24x7-ops
  X1, X9) and the 72-hour soak — plan 14 (this plan's `cap` covers one restart and 72 hours).
- A single `GracefulShutdown.install()` guarantee inside `@jeeta/platform` — plan 01b (this plan calls it only through
  `bootstrapService` and pins that with the component test).

