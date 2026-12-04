# Jeeta v2 Hardening (14) Implementation Plan (part 2 of 3)

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Make v2 survive a month alone: the phone's full recovery ladder (adb server restart, USB re-authorisation, USB port power cycle through the switchable hub, device reboot at most 3 a day) running by itself, a key rotation that re-seals every sealed value without ever losing one, a power-loss drill and a clean-machine drill with exact pass criteria and recorded evidence, an alert review that tunes alarms from real incidents without ever relaxing a P1, a 72-hour soak test (with the 8-day adb tail) that passes only on evidence, and the complete runbook set of spec §12.8.

**Architecture:** Three homes, each hexagonal. (1) The phone service (`v2/services/phone`): a pure ladder (`src/domain/recovery/ladder.ts`) decides the next rung from the device state, the UI and Appium health; the application's `RecoveryLadder` runs it on the 1 s ticker `phone.recovery-ladder` through the existing `device-recover` command and `phone.recover` job, which gain the four L3 rungs behind the new `UsbControl` port (adapter: `uhubctl` and the sysfs `authorized` file); its state rides on the `phone.device` heartbeat check. (2) `@jeeta/persistence-pg` gains one shared re-seal routine (`rewrapSealedColumns`, `runRewrapSecrets`) that auth, mail and monitor expose as `node dist/composition/cli.js rewrap-secrets [--check|--verify]`. (3) The host tool `@jeeta/ops` (plan 10) gains `secrets rotate`, `alert-review`, `soak`, `power-drill` and `verify-restore`, each a use case over plan 10's ports (three ports get one method each), plus two systemd units. The drills that need the real machine, phone, hub or power are exact owner procedures in the runbooks, with their pass criteria computed by `jeeta-ops` and their evidence recorded under `docs/v2/drills/`.

**Tech Stack:** TypeScript 6.0.3 (`strict`, `noUncheckedIndexedAccess`, `module: node20`, CommonJS), Node 24.21.0, pnpm 12.8.1 (catalog only), zod 4.6.5, Prisma 7.10.0 + `@prisma/adapter-pg` 7.10.0, pg 8.23.1, PostgreSQL 16.15, NATS 2.15, Jest 30.5.2 + @swc/jest 0.2.39; on the host: Ubuntu Server 24.04 LTS packages `uhubctl` (≥ 2.5.0, checked by the install script) and systemd; the Android emulator lane of plan 11 (`emulator` job, platform android-34). **No new npm package and no new catalog pin.**

**Spec:** `docs/superpowers/specs/2026-10-02-jeeta-v2-architecture-design.md` (sections §9.5 L0–L4 recovery ladder; §12.7 power loss; §12.8 runbooks; §10.2 secrets, key rotation, quarterly clean-machine drill; §12.2 power-switching hub, charge limit; §12.6 restore order; §15.2 "adb yetkisi yeniden başlatmadan ve 8 günden sonra da durur"; §3 B6 dead-man alarm, B7 72-hour soak; §14 M5) and
`docs/v2/contracts.md` (§0 D40, D186, D201, D233, D234, D282, D317; §1.7 error codes; §3.4 `@jeeta/persistence-pg`; §3.6 `@jeeta/crypto` `SecretBox`; §6.1(b) auth "Sealing"; §6.2(b) `mailbox_secrets`, `probe_marker_keys`; §6.5(a) phone env, §6.5(c) `device-recover`, §6.5(e) "Self-healing" and `UsbControl`, §6.5(f) `phone.device`, §6.5(i) host rules; §6.6(b) `alert_channels`, `probe_secrets`, local files, §6.6(g) `GET /snapshot`; §8 audit vocabularies; §9.3 host layout, §9.4 host jobs, §9.6 "Key rotation")

**Depends on:** every earlier plan, merged to `main` before this branch is cut: `2026-10-02-jeeta-v2-01a-foundation-workspace-libs.md`, `2026-10-02-jeeta-v2-01b-foundation-bus-persistence-infra.md` (with `-part-2.md`, `-part-3.md`: `tests/libs-contract`, `pg-subject.ts` `migratedSchema`), `2026-10-02-jeeta-v2-01c-foundation-arch-testkit-ci.md`, `2026-10-02-jeeta-v2-02-auth-service.md` (the sealed columns, `seed-operator.ts` as the CLI pattern), `2026-10-02-jeeta-v2-03-monitor-service.md` (with parts 2, 3: `state.json`, `RestoreStateUseCase`, `GET /snapshot`), `2026-10-02-jeeta-v2-04-gateway-console.md`, `2026-10-02-jeeta-v2-05-phone-liveness-device-experiments.md` (with part 2: `PHONE_USB_*` env, `install-phone-host.sh`, experiment `cap`, `docs/v2/device-experiments.md`), `2026-10-02-jeeta-v2-06-mail-service.md` (with parts 2, 3), `2026-10-02-jeeta-v2-07-conversation-service.md` (`restore-hold`, `global-stop.md`), `2026-10-02-jeeta-v2-08-agent-service.md`, `2026-10-02-jeeta-v2-09-email-end-to-end.md`, `2026-10-02-jeeta-v2-10-operations-baseline.md` (with part 2: `@jeeta/ops`, its ports, `FakeMachine`, `host-files.txt`, the runbooks), `2026-10-02-jeeta-v2-11-phone-messaging-core.md` (with parts 2–4: `DeviceRecover` in `application/use-cases/device-recover.use-case.ts`, `RecoverDeviceJob` in `application/use-cases/recover-device-job.use-case.ts`, `composition/messaging.ts`, `adapters/inbound/schedule/tickers.ts`, `checks.ts`, `wiring.ts`, the emulator lane, `phone-labels.ts`), `2026-10-02-jeeta-v2-12-instagram-dm.md` (with parts 2, 3: Task 1's shared decision reader `v2/tools/experiments-gate/decisions.mjs`, which Task 1 of this plan imports; and, only if its contingency Task 26 ran, the role-aware `AppFlowRegistry.get(accountPackage, role?)`, which Task 4's replacement of `recover-device-job.use-case.ts` keeps) and `2026-10-02-jeeta-v2-13-whatsapp.md` (their probe scenarios run in the soak; no selector, flow or screen of plans 12 and 13 is used here).

This plan is split in three files (PLAN-RULES 18), executed in order on the same branch: **part 1** (`2026-10-02-jeeta-v2-14-hardening.md`) holds the global sections, the Contract additions, the file map and Tasks 1–8 (the phone's recovery ladder); **part 2** (this file) Tasks 9–16 (re-sealing, key rotation, the ops ports, the alert review, the soak); **part 3** (`2026-10-02-jeeta-v2-14-hardening-part-3.md`) Tasks 17–26 (the power-loss drill, the clean-machine drill, the host wiring, the runbook set, the four experiment-gated contingencies, the owner's operations and the verification).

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

Both are in part 1 (`2026-10-02-jeeta-v2-14-hardening.md`): C14-1 … C14-11 and the full file map. Part 2 starts where
part 1 ended, on the same branch `feat/v2-14-hardening`, with every task of part 1 committed.

---

### Task 9: `rewrapSealedColumns` — one re-seal routine in `@jeeta/persistence-pg`

**Files:**
- Create: `v2/libs/persistence-pg/src/rewrap.ts`
- Modify: `v2/libs/persistence-pg/src/index.ts`
- Test: `v2/libs/persistence-pg/src/rewrap.spec.ts`, `v2/tests/libs-contract/test/rewrap-sealed-columns.contract.spec.ts`

**Interfaces:**
- Consumes: `SqlClient` (`$queryRawUnsafe`, `$executeRawUnsafe`), `txOf` (`src/prisma-like.ts`, plan 01b); `UnitOfWork`, `AuditLog`, `AuditEntry`, `TxHandle` from `@jeeta/persistence`; `Clock`, `IdGenerator`, `FakeClock`, `UuidV7Generator` from `@jeeta/kernel`; in the contract test `migratedSchema(pg)` (`tests/libs-contract/test/pg-subject.ts`, the shared-tables schema with `processed_commands`), `startPostgres` (`test/support.ts`), `requireDocker`, `removeTestContainers` from `@jeeta/test-kit`.
- Produces: the public additions of C14-7 — `SealedAad`, `SealedValueBox`, `SealedColumn`, `ColumnReport`, `RewrapMode`, `REWRAP_PAGE`, `REWRAP_USAGE`, `rewrapSealedColumns`, `formatRewrapReport`, `rewrapAuditDetail`, `runRewrapSecrets`.

Why one home (PLAN-RULES 15): three services re-seal the same way; only their column lists differ. The box is
structural, so `@jeeta/persistence-pg` gains no dependency on `@jeeta/crypto` — `SecretBox` satisfies it as it is.

- [ ] **Step 1: Write the failing tests**

`v2/libs/persistence-pg/src/rewrap.spec.ts`:

```ts
// v2/libs/persistence-pg/src/rewrap.spec.ts — the report, exit codes, audit and argument rules of the rewrap helper,
// over an in-memory SqlClient that answers the one SELECT and the one UPDATE (the SQL itself runs on a real PostgreSQL
// in tests/libs-contract/test/rewrap-sealed-columns.contract.spec.ts).
import { FakeClock, UuidV7Generator } from '@jeeta/kernel';
import type { AuditEntry, AuditLog, TxHandle, UnitOfWork } from '@jeeta/persistence';
import type { SqlClient } from './prisma-like';
import { formatRewrapReport, REWRAP_USAGE, runRewrapSecrets, type SealedColumn, type SealedValueBox } from './rewrap';

const T = '01900000-0000-7000-8000-000000000001';
/** `s1.<kid>.<rowId>`: opens only under the row it names. */
const box = (current: string, known: readonly string[]): SealedValueBox => ({
  currentKeyId: current,
  needsRewrap: (s) => { const kid = s.split('.')[1]; if (kid === undefined) throw new Error('FORMAT'); return kid !== current; },
  rewrap: (s, aad) => {
    const [, kid, row] = s.split('.');
    if (kid === undefined || !known.includes(kid) || row !== aad.rowId) throw new Error('AUTH_FAILED');
    return `s1.${current}.${row}`;
  },
  open: (s, aad) => {
    const [, kid, row] = s.split('.');
    if (kid === undefined || !known.includes(kid) || row !== aad.rowId) throw new Error('AUTH_FAILED');
    return `plain-${row}`;
  },
});
const memoryTable = (values: Array<[string, string]>): SqlClient & { rows: Map<string, string> } => {
  const rows = new Map(values);
  return {
    rows,
    $queryRawUnsafe: async <R>(_q: string, ...v: unknown[]) => [...rows].filter(([id]) => id > String(v[1])).sort().slice(0, Number(v[2])).map(([rowId, value]) => ({ rowId, value })) as R,
    $executeRawUnsafe: async (_q: string, ...v: unknown[]) => {
      const [next, , rowId, old] = v as string[];
      if (rows.get(rowId!) !== old) return 0;
      rows.set(rowId!, next!); return 1;
    },
  };
};
const COLUMN: SealedColumn = { table: 'operators', column: 'twoFactorSecret', rowIdSql: '"id"', shape: 'text' };

function deps(db: SqlClient, lines: string[], audits: AuditEntry[]) {
  const clock = new FakeClock();
  const audit: AuditLog = { append: async (_tx: TxHandle, e: AuditEntry) => { audits.push(e); }, prune: async () => 0 };
  const uow = { run: async (fn: (tx: TxHandle) => Promise<unknown>) => ({ kind: 'ran', value: await fn({} as TxHandle) }) } as unknown as UnitOfWork;
  return { db, uow, audit, ids: new UuidV7Generator(clock), clock, tenantId: T, service: 'auth' as const, columns: [COLUMN], box: box('k2', ['k1', 'k2']), print: (l: string) => lines.push(l) };
}

describe('rewrap-secrets (contracts §9.6, C14-7/C14-8)', () => {
  it('check counts, rewrap re-seals and audits once with the counts, a second run rewraps nothing', async () => {
    const db = memoryTable([['a', 's1.k1.a'], ['b', 's1.k1.b'], ['c', 's1.k2.c']]);
    const lines: string[] = [];
    const audits: AuditEntry[] = [];
    expect(await runRewrapSecrets(['--check'], deps(db, lines, audits))).toBe(3);
    expect(await runRewrapSecrets([], deps(db, lines, audits))).toBe(0);
    expect(await runRewrapSecrets([], deps(db, lines, audits))).toBe(0);
    expect(await runRewrapSecrets(['--check'], deps(db, lines, audits))).toBe(0);
    expect(lines).toEqual(['operators.twoFactorSecret 2/3 stale', 'operators.twoFactorSecret 2/3', 'operators.twoFactorSecret 0/3', 'operators.twoFactorSecret 0/3 stale']);
    expect([...db.rows.values()]).toEqual(['s1.k2.a', 's1.k2.b', 's1.k2.c']);
    expect(audits.map((a) => [a.action, a.actor, a.targetId, a.detail])).toEqual([
      ['SECRETS_REWRAPPED', { kind: 'system', id: 'auth:cli' }, 'k2', { kid: 'k2', total: 3, rewrapped: 2, skipped: 0, unopenable: 0, 'operators.twoFactorSecret': '2/3' }],
      ['SECRETS_REWRAPPED', { kind: 'system', id: 'auth:cli' }, 'k2', { kid: 'k2', total: 3, rewrapped: 0, skipped: 0, unopenable: 0, 'operators.twoFactorSecret': '0/3' }],
    ]);
  });

  it('a value that does not open is left as it is and fails the run (exit 1); a broken format counts the same', async () => {
    const db = memoryTable([['a', 's1.k0.a'], ['b', 's1.k1.elsewhere'], ['c', 'garbage'], ['d', 's1.k1.d']]);
    const lines: string[] = [];
    expect(await runRewrapSecrets([], deps(db, lines, []))).toBe(1);
    expect(lines).toEqual(['operators.twoFactorSecret 1/4 unopenable 3']);
    expect([...db.rows.values()]).toEqual(['s1.k0.a', 's1.k1.elsewhere', 'garbage', 's1.k2.d']);
  });

  it('verify opens every value and changes nothing: the clean-machine drill\'s unseal proof', async () => {
    const db = memoryTable([['a', 's1.k1.a'], ['b', 's1.k2.b'], ['c', 's1.k9.c']]);
    const lines: string[] = [];
    const audits: AuditEntry[] = [];
    expect(await runRewrapSecrets(['--verify'], deps(db, lines, audits))).toBe(1);
    expect(lines).toEqual(['operators.twoFactorSecret 2/3 opened unopenable 1']);
    expect([...db.rows.values()]).toEqual(['s1.k1.a', 's1.k2.b', 's1.k9.c']);
    expect(audits).toEqual([]);
  });

  it('pages through more rows than one page holds', async () => {
    const values: Array<[string, string]> = Array.from({ length: 450 }, (_, i) => [`r${String(i).padStart(3, '0')}`, `s1.k1.r${String(i).padStart(3, '0')}`]);
    const lines: string[] = [];
    expect(await runRewrapSecrets([], deps(memoryTable(values), lines, []))).toBe(0);
    expect(lines).toEqual(['operators.twoFactorSecret 450/450']);
  });

  it('extra reports (the monitor state.json copies) join the lines and the exit code; anything but --check is the usage', async () => {
    const lines: string[] = [];
    const d = { ...deps(memoryTable([]), lines, []), extra: async () => [{ table: 'state.json', column: 'alertChannels', total: 2, stale: 1, rewrapped: 0, skipped: 0, unopenable: 0, opened: 0 }] };
    expect(await runRewrapSecrets(['--check'], d)).toBe(3);
    expect(lines).toEqual(['operators.twoFactorSecret 0/0 stale', 'state.json.alertChannels 1/2 stale']);
    for (const bad of [['--all'], ['--check', '--verify'], ['check']]) expect(await runRewrapSecrets(bad, deps(memoryTable([]), lines, []))).toBe(2);
    expect(lines.slice(-1)).toEqual([REWRAP_USAGE]);
    expect(formatRewrapReport([], 'check')).toEqual({ lines: [], exitCode: 0 });
  });
});
```

`v2/tests/libs-contract/test/rewrap-sealed-columns.contract.spec.ts`:

```ts
// v2/tests/libs-contract/test/rewrap-sealed-columns.contract.spec.ts — rewrapSealedColumns on a real PostgreSQL 16 (C14-7):
// the paging SELECT, the compare-and-set UPDATE (text and the jsonb `{ "sealed" }` shape, with a key-id column), the
// tenant filter, and a row the service changed meanwhile left alone. The box is a structural stand-in that opens a
// value only under the row it was sealed for (the real SecretBox runs in each service's rewrap component test).
import { requireDocker, removeTestContainers, type PgContainer } from '@jeeta/test-kit';
import { formatRewrapReport, rewrapSealedColumns, type SealedColumn, type SealedValueBox, type SqlClient } from '@jeeta/persistence-pg';
import { migratedSchema, type PgSchemaHandle } from './pg-subject';
import { startPostgres } from './support';

const T = '01900000-0000-7000-8000-000000000001';
const OTHER = '01900000-0000-7000-8000-000000000002';
/** `s1#<kid>#<rowId>#<plain>`: opens only under its own row id and a key of the ring. */
function box(ring: readonly string[]): SealedValueBox {
  const parts = (s: string): string[] => { const p = s.split('#'); if (p.length !== 4 || p[0] !== 's1') throw new Error('FORMAT'); return p; };
  const open = (s: string, rowId: string): string => {
    const [, kid, row, plain] = parts(s);
    if (!ring.includes(kid ?? '') || row !== rowId) throw new Error('AUTH_FAILED');
    return plain ?? '';
  };
  return {
    currentKeyId: ring[0] ?? '',
    needsRewrap: (s) => parts(s)[1] !== ring[0],
    open: (s, aad) => open(s, aad.rowId),
    rewrap: (s, aad) => `s1#${ring[0] ?? ''}#${aad.rowId}#${open(s, aad.rowId)}`,
  };
}
const COLUMNS: SealedColumn[] = [
  { table: 'vault', column: 'secret', rowIdSql: '"id"', shape: 'text', keyIdColumn: 'keyId' },
  { table: 'processed_commands', column: 'response', rowIdSql: `"subject" || ':' || "idempotencyKey"`, shape: 'json-sealed' },
];

let pg: PgContainer;
let h: PgSchemaHandle;
beforeAll(async () => {
  await requireDocker();
  pg = await startPostgres();
  h = await migratedSchema(pg);
  await h.prisma.$executeRawUnsafe(`CREATE TABLE "vault" ("id" TEXT PRIMARY KEY, "tenantId" TEXT NOT NULL, "secret" TEXT, "keyId" TEXT)`);
});
afterAll(async () => {
  await h?.dispose();
  await removeTestContainers();
});

describe('rewrapSealedColumns (real PostgreSQL 16)', () => {
  it('re-seals stale values page by page, skips nulls, other tenants and unsealed replies, and is idempotent', async () => {
    const db: SqlClient = h.prisma;
    for (let i = 0; i < 5; i += 1) await db.$executeRawUnsafe(`INSERT INTO "vault" VALUES ($1, $2, $3, 'k1')`, `r${i}`, T, `s1#k1#r${i}#p${i}`);
    await db.$executeRawUnsafe(`INSERT INTO "vault" VALUES ('r9', $1, NULL, NULL), ('o1', $2, 's1#k1#o1#x', 'k1'), ('bad', $1, 's1#k1#elsewhere#x', 'k1')`, T, OTHER);
    await db.$executeRawUnsafe(`INSERT INTO "processed_commands" ("tenantId", "subject", "idempotencyKey", "requestHash", "response") VALUES
      ($1, 'v2.auth.cmd.login', 'a', 'h', '{"sealed":"s1#k1#v2.auth.cmd.login:a#ok"}'::jsonb), ($1, 'v2.auth.cmd.login', 'b', 'h', '{"expired":true}'::jsonb),
      ($1, 'v2.auth.cmd.logout', 'c', 'h', '{"ok":true,"data":{}}'::jsonb)`, T);
    const run = (mode: 'rewrap' | 'check' | 'verify') => rewrapSealedColumns(db, { tenantId: T, service: 'auth', columns: COLUMNS, box: box(['k2', 'k1']), mode, pageSize: 2 });
    expect(formatRewrapReport(await run('check'), 'check')).toEqual({ lines: ['vault.secret 6/6 stale', 'processed_commands.response 1/1 stale'], exitCode: 3 });
    expect(formatRewrapReport(await run('rewrap'), 'rewrap')).toEqual({ lines: ['vault.secret 5/6 unopenable 1', 'processed_commands.response 1/1'], exitCode: 1 });
    expect((await run('rewrap')).map((r) => r.rewrapped)).toEqual([0, 0]);
    expect(formatRewrapReport(await run('verify'), 'verify').lines).toEqual(['vault.secret 5/6 opened unopenable 1', 'processed_commands.response 1/1 opened']);
    const rows = await db.$queryRawUnsafe<Array<{ id: string; secret: string; keyId: string }>>(`SELECT "id", "secret", "keyId" FROM "vault" WHERE "secret" IS NOT NULL ORDER BY 1`);
    expect(rows).toEqual([
      { id: 'bad', secret: 's1#k1#elsewhere#x', keyId: 'k1' }, { id: 'o1', secret: 's1#k1#o1#x', keyId: 'k1' },
      ...[0, 1, 2, 3, 4].map((i) => ({ id: `r${i}`, secret: `s1#k2#r${i}#p${i}`, keyId: 'k2' })),
    ]);
    const replies = await db.$queryRawUnsafe<Array<{ k: string; response: unknown }>>(`SELECT "idempotencyKey" AS k, "response" FROM "processed_commands" ORDER BY 1`);
    expect(replies).toEqual([{ k: 'a', response: { sealed: 's1#k2#v2.auth.cmd.login:a#ok' } }, { k: 'b', response: { expired: true } }, { k: 'c', response: { ok: true, data: {} } }]);
  });

  it('a value the service changed between the read and the write is skipped, never overwritten', async () => {
    await h.prisma.$executeRawUnsafe(`DELETE FROM "vault"`);
    await h.prisma.$executeRawUnsafe(`INSERT INTO "vault" VALUES ('z1', $1, 's1#k1#z1#p', 'k1')`, T);
    const racing: SqlClient = {
      $queryRawUnsafe: async <R>(q: string, ...v: unknown[]): Promise<R> => {
        const rows = await h.prisma.$queryRawUnsafe<R>(q, ...v);
        await h.prisma.$executeRawUnsafe(`UPDATE "vault" SET "secret" = 's1#k2#z1#new'`);
        return rows;
      },
      $executeRawUnsafe: (q: string, ...v: unknown[]) => h.prisma.$executeRawUnsafe(q, ...v),
    };
    const [r] = await rewrapSealedColumns(racing, { tenantId: T, service: 'auth', columns: [COLUMNS[0]!], box: box(['k2', 'k1']), mode: 'rewrap' });
    expect(r).toMatchObject({ total: 1, stale: 1, rewrapped: 0, skipped: 1 });
    expect(await h.prisma.$queryRawUnsafe(`SELECT "secret" FROM "vault"`)).toEqual([{ secret: 's1#k2#z1#new' }]);
  });

  it('refuses a table or column name that is not a plain identifier', async () => {
    await expect(rewrapSealedColumns(h.prisma, { tenantId: T, service: 'auth', columns: [{ table: 'vault"; DROP TABLE "vault"; --', column: 'secret', rowIdSql: '"id"', shape: 'text' }], box: box(['k1']), mode: 'check' }))
      .rejects.toThrow('not a plain identifier');
  });
});
```

- [ ] **Step 2: Run them and see them fail**

Run from `v2/`: `pnpm --filter @jeeta/persistence-pg exec jest --config jest.config.cjs src/rewrap.spec.ts`
Expected: FAIL — `Cannot find module './rewrap'`.

Run from `v2/`: `pnpm --filter @jeeta/libs-contract-tests exec jest --config jest.contract.config.cjs --runInBand test/rewrap-sealed-columns.contract.spec.ts`
Expected: FAIL — `Module '"@jeeta/persistence-pg"' has no exported member 'rewrapSealedColumns'`.

- [ ] **Step 3: Write the routine and export it**

`v2/libs/persistence-pg/src/rewrap.ts`:

```ts
// v2/libs/persistence-pg/src/rewrap.ts — re-seals a service's sealed columns under the current key of its ring (spec §10.2
// "Anahtar döndürme işi satırları yeni anahtar kimliğine yeniden mühürler ve sayıları kaydeder"; contracts §9.6, C14-7).
// One home for auth, mail and monitor (`node dist/composition/cli.js rewrap-secrets [--check]`). Each row is its own
// statement (its own transaction) and a compare-and-set on the old value: a row the running service changed meanwhile
// is left alone and counted as `skipped`, never overwritten.
import type { Clock, IdGenerator } from '@jeeta/kernel';
import type { AuditLog, UnitOfWork } from '@jeeta/persistence';
import type { SqlClient } from './prisma-like';

/** The part of `@jeeta/crypto`'s SecretBox this needs (structural: persistence-pg does not depend on crypto). */
export interface SealedValueBox {
  readonly currentKeyId: string;
  needsRewrap(sealed: string): boolean;
  rewrap(sealed: string, aad: SealedAad): string;
  open(sealed: string, aad: SealedAad): string;
}
export interface SealedAad { tenantId: string; service: 'auth' | 'mail' | 'monitor'; table: string; column: string; rowId: string }

/** One sealed column. `table`, `column` and `keyIdColumn` are identifiers from code (checked); `rowIdSql` is a fixed SQL
 *  expression of the owning service's table section (contracts §6.x(b)) giving the AAD row id — never input. */
export interface SealedColumn {
  table: string;
  column: string;
  rowIdSql: string;
  /** `text`: the column holds `s1.…`; `json-sealed`: a jsonb column holding `{ "sealed": "s1.…" }` (auth's
   *  processed_commands replies, D266) — other shapes (`{ "expired": true }`, unsealed replies) are not sealed values. */
  shape: 'text' | 'json-sealed';
  /** A column that names the sealing key (mail `mailbox_secrets.keyId`): set to the new kid with the value. */
  keyIdColumn?: string;
}

export interface ColumnReport { table: string; column: string; total: number; stale: number; rewrapped: number; skipped: number; unopenable: number; opened: number }
/** rewrap: re-seal what is stale; check: count what is stale (reads only key ids); verify: open every value (the
 *  clean-machine drill's proof that the restored rings unseal everything, spec §10.2). */
export type RewrapMode = 'rewrap' | 'check' | 'verify';

const IDENT_RE = /^[A-Za-z][A-Za-z0-9_]{0,62}$/;
const ROW_ID_SQL_RE = /^[A-Za-z0-9_"' :|]+$/;
export const REWRAP_PAGE = 200;

function checked(c: SealedColumn): void {
  if (!IDENT_RE.test(c.table) || !IDENT_RE.test(c.column) || (c.keyIdColumn !== undefined && !IDENT_RE.test(c.keyIdColumn)) || !ROW_ID_SQL_RE.test(c.rowIdSql)) {
    throw new Error(`rewrapSealedColumns: ${c.table}.${c.column} is not a plain identifier`);
  }
}

/** Walks every non-null value of each column of `tenantId` in row-id order, 200 rows a page. `check` only counts the values
 *  sealed under another key (`stale`); `rewrap` re-seals them (`SealedValueBox.rewrap`, same AAD); `verify` opens every
 *  value and changes nothing. A value that does not open (unknown key, broken format, wrong AAD) is counted
 *  `unopenable` and left as it is. */
export async function rewrapSealedColumns(db: SqlClient, o: {
  tenantId: string; service: 'auth' | 'mail' | 'monitor'; columns: readonly SealedColumn[]; box: SealedValueBox; mode: RewrapMode; pageSize?: number;
}): Promise<ColumnReport[]> {
  const reports: ColumnReport[] = [];
  for (const c of o.columns) {
    checked(c);
    const value = c.shape === 'text' ? `"${c.column}"` : `("${c.column}"->>'sealed')`;
    const r: ColumnReport = { table: c.table, column: c.column, total: 0, stale: 0, rewrapped: 0, skipped: 0, unopenable: 0, opened: 0 };
    let after = '';
    for (;;) {
      const rows = await db.$queryRawUnsafe<Array<{ rowId: string; value: string }>>(
        `SELECT (${c.rowIdSql}) AS "rowId", ${value} AS "value" FROM "${c.table}" WHERE "tenantId" = $1 AND ${value} IS NOT NULL AND (${c.rowIdSql}) > $2 ORDER BY 1 LIMIT $3`,
        o.tenantId, after, o.pageSize ?? REWRAP_PAGE);
      for (const row of rows) {
        r.total += 1;
        const aad: SealedAad = { tenantId: o.tenantId, service: o.service, table: c.table, column: c.column, rowId: row.rowId };
        if (o.mode === 'verify') {
          try { o.box.open(row.value, aad); r.opened += 1; } catch { r.unopenable += 1; }
          continue;
        }
        let stale: boolean;
        try { stale = o.box.needsRewrap(row.value); } catch { r.unopenable += 1; continue; }
        if (!stale) continue;
        r.stale += 1;
        if (o.mode === 'check') continue;
        let next: string;
        try {
          next = o.box.rewrap(row.value, aad);
        } catch {
          r.unopenable += 1;
          continue;
        }
        const set = c.shape === 'text' ? `"${c.column}" = $1` : `"${c.column}" = jsonb_set("${c.column}", '{sealed}', to_jsonb($1::text))`;
        const kid = c.keyIdColumn === undefined ? '' : `, "${c.keyIdColumn}" = $5`;
        const params: unknown[] = [next, o.tenantId, row.rowId, row.value, ...(c.keyIdColumn === undefined ? [] : [o.box.currentKeyId])];
        const n = await db.$executeRawUnsafe(`UPDATE "${c.table}" SET ${set}${kid} WHERE "tenantId" = $2 AND (${c.rowIdSql}) = $3 AND ${value} = $4`, ...params);
        if (n === 1) r.rewrapped += 1; else r.skipped += 1;
      }
      const last = rows[rows.length - 1];
      if (last === undefined || rows.length < (o.pageSize ?? REWRAP_PAGE)) break;
      after = last.rowId;
    }
    reports.push(r);
  }
  return reports;
}

/** What `rewrap-secrets` prints and exits with (contracts §9.6, C14-8). rewrap: `<table>.<column> <rewrapped>/<total>`
 *  (+ ` skipped <n>` / ` unopenable <n>` when not zero), exit 0, or 1 when any value did not open. check:
 *  `<table>.<column> <stale>/<total> stale`, exit 0 when nothing is stale, 3 when something is, 1 when a value is
 *  unopenable. verify: `<table>.<column> <opened>/<total> opened`, exit 0 when every value opened, else 1. */
export function formatRewrapReport(reports: readonly ColumnReport[], mode: RewrapMode): { lines: string[]; exitCode: 0 | 1 | 3 } {
  const lines = reports.map((r) => {
    const extra = `${r.skipped > 0 ? ` skipped ${r.skipped}` : ''}${r.unopenable > 0 ? ` unopenable ${r.unopenable}` : ''}`;
    if (mode === 'rewrap') return `${r.table}.${r.column} ${r.rewrapped}/${r.total}${extra}`;
    return mode === 'check' ? `${r.table}.${r.column} ${r.stale}/${r.total} stale${extra}` : `${r.table}.${r.column} ${r.opened}/${r.total} opened${extra}`;
  });
  const unopenable = reports.some((r) => r.unopenable > 0);
  if (unopenable) return { lines, exitCode: 1 };
  return { lines, exitCode: mode === 'check' && reports.some((r) => r.stale > 0) ? 3 : 0 };
}

/** The audit detail of SECRETS_REWRAPPED (flat, AuditEntry rule): the new kid, the sums, and `<table>.<column>` →
 *  "<rewrapped>/<total>". */
export function rewrapAuditDetail(reports: readonly ColumnReport[], kid: string): Record<string, string | number> {
  const sum = (k: 'total' | 'rewrapped' | 'skipped' | 'unopenable'): number => reports.reduce((n, r) => n + r[k], 0);
  const detail: Record<string, string | number> = { kid, total: sum('total'), rewrapped: sum('rewrapped'), skipped: sum('skipped'), unopenable: sum('unopenable') };
  for (const r of reports) detail[`${r.table}.${r.column}`] = `${r.rewrapped}/${r.total}`;
  return detail;
}

export const REWRAP_USAGE = 'usage: node dist/composition/cli.js rewrap-secrets [--check|--verify]';

/** The body of every `cli.js rewrap-secrets [--check|--verify]` (auth, mail, monitor; contracts §9.6, C14-8): parses the
 *  argument, walks the service's sealed columns, adds `extra` reports (monitor: the copies in state.json), prints one
 *  line per column, and in rewrap mode writes one SECRETS_REWRAPPED audit row (actor `<service>:cli`, target the new
 *  kid). Exit codes of `formatRewrapReport`; 2 = bad usage. Prints table and column names and counts only. */
export async function runRewrapSecrets(args: readonly string[], d: {
  db: SqlClient; uow: UnitOfWork; audit: AuditLog; ids: IdGenerator; clock: Clock; tenantId: string;
  service: 'auth' | 'mail' | 'monitor'; columns: readonly SealedColumn[]; box: SealedValueBox;
  extra?: (mode: RewrapMode) => Promise<ColumnReport[]>; print: (line: string) => void;
}): Promise<number> {
  const mode: RewrapMode | null = args.length === 0 ? 'rewrap' : args.length !== 1 ? null : args[0] === '--check' ? 'check' : args[0] === '--verify' ? 'verify' : null;
  if (mode === null) { d.print(REWRAP_USAGE); return 2; }
  const reports = [
    ...(await rewrapSealedColumns(d.db, { tenantId: d.tenantId, service: d.service, columns: d.columns, box: d.box, mode })),
    ...(d.extra === undefined ? [] : await d.extra(mode)),
  ];
  const out = formatRewrapReport(reports, mode);
  for (const line of out.lines) d.print(line);
  if (mode === 'rewrap') {
    await d.uow.run(async (tx) => d.audit.append(tx, {
      id: d.ids.next(), tenantId: d.tenantId, at: d.clock.wallNow(), actor: { kind: 'system', id: `${d.service}:cli` },
      action: 'SECRETS_REWRAPPED', targetKind: 'secret-key-ring', targetId: d.box.currentKeyId, correlationId: null,
      detail: rewrapAuditDetail(reports, d.box.currentKeyId),
    }));
  }
  return out.exitCode;
}
```

`v2/libs/persistence-pg/src/index.ts` — after the line `export { pgPing, probeFreshPg } from './liveness';` insert:

```ts
export type { SealedValueBox, SealedAad, SealedColumn, ColumnReport, RewrapMode } from './rewrap';
export { rewrapSealedColumns, formatRewrapReport, rewrapAuditDetail, runRewrapSecrets, REWRAP_PAGE, REWRAP_USAGE } from './rewrap';
```

- [ ] **Step 4: Run them and see them pass**

Run from `v2/`: `pnpm --filter @jeeta/persistence-pg exec jest --config jest.config.cjs src/rewrap.spec.ts && pnpm --filter @jeeta/libs-contract-tests exec jest --config jest.contract.config.cjs --runInBand test/rewrap-sealed-columns.contract.spec.ts && pnpm exec tsc -b libs/persistence-pg tests/libs-contract`
Expected: `Tests: 5 passed, 5 total`; then `Tests: 3 passed, 3 total` on PostgreSQL 16; `tsc -b` prints nothing.

- [ ] **Step 5: Commit**

```bash
cd .. && git add v2/libs/persistence-pg/src/rewrap.ts v2/libs/persistence-pg/src/rewrap.spec.ts v2/libs/persistence-pg/src/index.ts \
  v2/tests/libs-contract/test/rewrap-sealed-columns.contract.spec.ts \
  && git commit -m "feat(v2-libs): re-seal sealed columns under the current key with a compare-and-set per row" && cd v2
```

### Task 10: `auth` — `node dist/composition/cli.js rewrap-secrets [--check|--verify]`

**Files:**
- Create: `v2/services/auth/src/composition/cli.ts`
- Test: `v2/services/auth/test/component/rewrap-secrets.component.spec.ts`

**Interfaces:**
- Consumes: `runRewrapSecrets`, `REWRAP_USAGE`, `SealedColumn` (Task 9); `PrismaUnitOfWork`, `PgAuditLog`, `PgConsumedEvents`, `PgProcessedCommands` from `@jeeta/persistence-pg`; `createSecretBox`, `parseKeyRing` from `@jeeta/crypto`; `BaseEnvSchema`, `DatabaseEnvSchema`, `loadConfig`, `readSecretFile` from `@jeeta/platform`; `createPrismaClient(connectionString: string, opts: { max: number; schema?: string }): PrismaClient` (plan 02 Task 6; contracts §9.2, D82 — the test binds the suite schema with `{ schema }`, the CLI passes none as in production; `@jeeta/persistence-pg` issues raw SQL only, so the CLI's work follows the `search_path` of the URL it is given); the auth migrations (the default tenant row, plan 02 C13); `createTestSchema`, `startPostgres`, `requireDocker` from `@jeeta/test-kit`.
- Produces: `AUTH_SEALED_COLUMNS` — `operators.twoFactorSecret`, `two_factor_challenges.pendingSecret`, `refresh_tokens.successorSealed`, `signing_keys.privateKeySealed` (row id `kid`) and the sealed replies of `processed_commands` (`{ "sealed" }`, row id `<subject>:<idempotencyKey>`, D266); `AuthCliEnvSchema` (`DATABASE_URL_FILE`, `DB_POOL_MAX`, `TENANT_ID`, `AUTH_SECRET_KEYS_FILE`); `rewrapSecretsCli(argv, env?, print?): Promise<number>`; the image's `node dist/composition/cli.js rewrap-secrets [--check|--verify]` (C14-8), run with the service's own compose environment (`docker compose run --rm --no-deps -T auth …`).

- [ ] **Step 1: Write the failing test**

`v2/services/auth/test/component/rewrap-secrets.component.spec.ts`:

```ts
// v2/services/auth/test/component/rewrap-secrets.component.spec.ts — key rotation on PostgreSQL through the real CLI entry
// (spec §10.2; contracts §9.6; C14-8): values sealed under the old key are re-sealed under the new one, the audit row is
// written, a second run rewraps nothing, and --verify proves every value opens.
import { mkdtempSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { DEFAULT_TENANT_ID } from '@jeeta/contracts';
import { createSecretBox, parseKeyRing } from '@jeeta/crypto';
import { createTestSchema, requireDocker, startPostgres, type PgContainer, type TestSchema } from '@jeeta/test-kit';
import { createPrismaClient, type PrismaClient } from '../../src/adapters/outbound/persistence/prisma-client';
import { rewrapSecretsCli } from '../../src/composition/cli';

jest.setTimeout(120_000);
const T = DEFAULT_TENANT_ID;
const OLD = `k20261001-aaaaaa:${Buffer.alloc(32, 1).toString('base64')}`;
const NEW = `k20261003-bbbbbb:${Buffer.alloc(32, 2).toString('base64')}`;
const OP = '01900000-0000-7000-8000-0000000000a1';
const KID = 'k-20261001-abcdef';
const aad = (table: string, column: string, rowId: string) => ({ tenantId: T, service: 'auth' as const, table, column, rowId });
let pg: PgContainer;
let schema: TestSchema;
let db: PrismaClient;
const dir = mkdtempSync(join(tmpdir(), 'jeeta-auth-rewrap-'));
const file = (name: string, content: string): string => { const p = join(dir, name); writeFileSync(p, content, { mode: 0o400 }); return p; };
let env: Record<string, string>;
const lines: string[] = [];
const run = (...args: string[]) => rewrapSecretsCli(['rewrap-secrets', ...args], env, (l) => lines.push(l));

beforeAll(async () => {
  await requireDocker();
  pg = await startPostgres();
  schema = await createTestSchema(pg, { service: 'auth', serviceDir: resolve(__dirname, '../..') });
  db = createPrismaClient(schema.runtimeUrl, { max: 2, schema: schema.schema });
  const old = createSecretBox(parseKeyRing(OLD));
  await db.$executeRawUnsafe(`INSERT INTO "operators" ("id", "tenantId", "email", "passwordHash", "name", "twoFactorEnabled", "twoFactorSecret", "updatedAt")
    VALUES ($1, $2, 'operator@example.com', 'x', 'Operator', true, $3, now())`, OP, T, old.seal('JBSWY3DPEHPK3PXP', aad('operators', 'twoFactorSecret', OP)));
  await db.$executeRawUnsafe(`INSERT INTO "signing_keys" ("kid", "tenantId", "publicJwk", "privateKeySealed", "status") VALUES ($1, $2, '{}'::jsonb, $3, 'ACTIVE')`,
    KID, T, old.seal('-----BEGIN PRIVATE KEY-----', aad('signing_keys', 'privateKeySealed', KID)));
  await db.$executeRawUnsafe(`INSERT INTO "processed_commands" ("tenantId", "subject", "idempotencyKey", "requestHash", "response") VALUES ($1, 'v2.auth.cmd.login', 'k1', 'h', $2::jsonb)`,
    T, JSON.stringify({ sealed: old.seal('{"ok":true}', aad('processed_commands', 'response', 'v2.auth.cmd.login:k1')) }));
  env = { DATABASE_URL_FILE: file('database_url', schema.runtimeUrl), AUTH_SECRET_KEYS_FILE: file('secret_keys', `${NEW},${OLD}`) };
});
afterAll(async () => {
  await db?.$disconnect();
  await schema?.drop();
  await pg?.stop();
});

describe('auth rewrap-secrets on PostgreSQL', () => {
  it('check → rewrap → rewrap → check → verify: every value moves to the new key once and still opens', async () => {
    expect(await run('--check')).toBe(3);
    expect(await run()).toBe(0);
    expect(await run()).toBe(0);
    expect(await run('--check')).toBe(0);
    expect(await run('--verify')).toBe(0);
    expect(lines.slice(5, 10)).toEqual(['operators.twoFactorSecret 1/1', 'two_factor_challenges.pendingSecret 0/0', 'refresh_tokens.successorSealed 0/0', 'signing_keys.privateKeySealed 1/1', 'processed_commands.response 1/1']);
    expect(lines.slice(-5)).toEqual(['operators.twoFactorSecret 1/1 opened', 'two_factor_challenges.pendingSecret 0/0 opened', 'refresh_tokens.successorSealed 0/0 opened', 'signing_keys.privateKeySealed 1/1 opened', 'processed_commands.response 1/1 opened']);
    const box = createSecretBox(parseKeyRing(NEW));
    const [op] = await db.$queryRawUnsafe<Array<{ s: string }>>(`SELECT "twoFactorSecret" AS s FROM "operators" WHERE "id" = $1`, OP);
    expect(box.open(op?.s ?? '', aad('operators', 'twoFactorSecret', OP))).toBe('JBSWY3DPEHPK3PXP');
    const audits = await db.$queryRawUnsafe<Array<{ actorId: string; targetId: string; detail: Record<string, unknown> }>>(`SELECT "actorId", "targetId", "detail" FROM "audit_log" WHERE "action" = 'SECRETS_REWRAPPED' ORDER BY "at"`);
    expect(audits.map((a) => [a.actorId, a.targetId, a.detail['rewrapped']])).toEqual([['auth:cli', 'k20261003-bbbbbb', 3], ['auth:cli', 'k20261003-bbbbbb', 0]]);
    expect(lines.join('\n')).not.toMatch(/JBSWY|PRIVATE KEY|example\.com/);
  });

  it('a ring that lost the key of a value: --verify exits 1 and names only the column', async () => {
    const out: string[] = [];
    const third = `k20261004-cccccc:${Buffer.alloc(32, 3).toString('base64')}`;
    expect(await rewrapSecretsCli(['rewrap-secrets', '--verify'], { ...env, AUTH_SECRET_KEYS_FILE: file('other_keys', third) }, (l) => out.push(l))).toBe(1);
    expect(out[0]).toBe('operators.twoFactorSecret 0/1 opened unopenable 1');
    expect(await rewrapSecretsCli(['rotate'], env, (l) => out.push(l))).toBe(2);
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run from `v2/`: `pnpm --filter @jeeta/auth exec jest --config jest.contract.config.cjs --runInBand test/component/rewrap-secrets.component.spec.ts`
Expected: FAIL — `Cannot find module '../../src/composition/cli'`.

- [ ] **Step 3: Write the command**

`v2/services/auth/src/composition/cli.ts`:

```ts
// v2/services/auth/src/composition/cli.ts — `node dist/composition/cli.js rewrap-secrets [--check|--verify]` (spec §10.2;
// contracts §9.6; plan 14 C14-8): re-seals auth's sealed values under the current key of AUTH_SECRET_KEYS_FILE. Run by
// `jeeta-ops secrets rotate auth` through `docker compose run --rm --no-deps -T auth …` (the auth service's own env).
import { z } from 'zod';
import { SystemClock, UuidV7Generator } from '@jeeta/kernel';
import { createSecretBox, parseKeyRing } from '@jeeta/crypto';
import { PgAuditLog, PgConsumedEvents, PgProcessedCommands, PrismaUnitOfWork, REWRAP_USAGE, runRewrapSecrets, type SealedColumn } from '@jeeta/persistence-pg';
import { BaseEnvSchema, DatabaseEnvSchema, loadConfig, readSecretFile } from '@jeeta/platform';
import { createPrismaClient } from '../adapters/outbound/persistence/prisma-client';

/** Contracts §6.1(b) "Sealing": the four sealed columns and the sealed stored replies (AAD row `<subject>:<key>`, D266). */
export const AUTH_SEALED_COLUMNS: readonly SealedColumn[] = [
  { table: 'operators', column: 'twoFactorSecret', rowIdSql: '"id"', shape: 'text' },
  { table: 'two_factor_challenges', column: 'pendingSecret', rowIdSql: '"id"', shape: 'text' },
  { table: 'refresh_tokens', column: 'successorSealed', rowIdSql: '"id"', shape: 'text' },
  { table: 'signing_keys', column: 'privateKeySealed', rowIdSql: '"kid"', shape: 'text' },
  { table: 'processed_commands', column: 'response', rowIdSql: `"subject" || ':' || "idempotencyKey"`, shape: 'json-sealed' },
];

export const AuthCliEnvSchema = z.object({ ...DatabaseEnvSchema.shape, TENANT_ID: BaseEnvSchema.shape.TENANT_ID, AUTH_SECRET_KEYS_FILE: z.string().min(1) });

export async function rewrapSecretsCli(argv: readonly string[], env: Record<string, string | undefined> = process.env, print: (line: string) => void = (l) => console.log(l)): Promise<number> {
  const [command, ...args] = argv;
  if (command !== 'rewrap-secrets') { print(REWRAP_USAGE); return 2; }
  const cfg = loadConfig(AuthCliEnvSchema, env);
  const prisma = createPrismaClient(readSecretFile(cfg.DATABASE_URL_FILE), { max: cfg.DB_POOL_MAX });
  try {
    const clock = new SystemClock();
    return await runRewrapSecrets(args, {
      db: prisma, uow: new PrismaUnitOfWork(prisma, { consumed: new PgConsumedEvents(prisma), processed: new PgProcessedCommands(prisma), clock }),
      audit: new PgAuditLog(prisma), ids: new UuidV7Generator(clock), clock, tenantId: cfg.TENANT_ID, service: 'auth',
      columns: AUTH_SEALED_COLUMNS, box: createSecretBox(parseKeyRing(readSecretFile(cfg.AUTH_SECRET_KEYS_FILE))), print,
    });
  } finally {
    await prisma.$disconnect();
  }
}

if (require.main === module) {
  rewrapSecretsCli(process.argv.slice(2)).then(
    (code) => process.exit(code),
    (e: unknown) => { console.error(e instanceof Error ? `${e.name}: ${e.message}` : 'rewrap-secrets failed'); process.exit(1); },
  );
}
```

The `auth` image already carries every file of `dist/` (its Dockerfile copies the built package), so `cli.js` is in the
image without a Dockerfile change.

- [ ] **Step 4: Run it and see it pass**

Run from `v2/`: `pnpm --filter @jeeta/auth exec jest --config jest.contract.config.cjs --runInBand test/component/rewrap-secrets.component.spec.ts && pnpm exec tsc -b services/auth`
Expected: `Tests: 2 passed, 2 total` on PostgreSQL 16; `tsc -b` prints nothing.

- [ ] **Step 5: Commit**

```bash
cd .. && git add v2/services/auth/src/composition/cli.ts v2/services/auth/test/component/rewrap-secrets.component.spec.ts \
  && git commit -m "feat(v2-auth): re-seal the sealed values with rewrap-secrets after a key rotation" && cd v2
```

### Task 11: `mail` — `node dist/composition/cli.js rewrap-secrets [--check|--verify]`

**Files:**
- Create: `v2/services/mail/src/composition/cli.ts`
- Test: `v2/services/mail/test/component/rewrap-secrets.component.spec.ts`

**Interfaces:**
- Consumes: `runRewrapSecrets`, `REWRAP_USAGE`, `SealedColumn` (Task 9); `PrismaUnitOfWork`, `PgAuditLog`, `PgConsumedEvents`, `PgProcessedCommands` from `@jeeta/persistence-pg`; `createSecretBox`, `parseKeyRing` from `@jeeta/crypto`; `BaseEnvSchema`, `DatabaseEnvSchema`, `loadConfig`, `readSecretFile` from `@jeeta/platform`; `createPrismaClient(connectionString: string, opts: { max: number; schema?: string }): PrismaClient` (plan 06 Task 1; contracts §9.2, D82); the mail migrations (`mailboxes`, `mailbox_secrets`, `probe_marker_keys`); `createTestSchema`, `startPostgres`, `requireDocker` from `@jeeta/test-kit`.
- Produces: `MAIL_SEALED_COLUMNS` — `mailbox_secrets.sealed` (row id `mailboxId`; its `keyId` column follows the value) and `probe_marker_keys.sealed` (row id `kid`); `MailCliEnvSchema` (`DATABASE_URL_FILE`, `DB_POOL_MAX`, `TENANT_ID`, `MAIL_SECRET_KEYS_FILE`); `rewrapSecretsCli(argv, env?, print?): Promise<number>`; the image's `node dist/composition/cli.js rewrap-secrets [--check|--verify]` (C14-8), run with the service's own compose environment (`docker compose run --rm --no-deps -T mail …`).

- [ ] **Step 1: Write the failing test**

`v2/services/mail/test/component/rewrap-secrets.component.spec.ts`:

```ts
// v2/services/mail/test/component/rewrap-secrets.component.spec.ts — mail's sealed columns re-sealed on PostgreSQL
// (contracts §9.6; C14-8): mailbox_secrets gets the new keyId with the value; probe_marker_keys follow.
import { mkdtempSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { DEFAULT_TENANT_ID } from '@jeeta/contracts';
import { createSecretBox, parseKeyRing } from '@jeeta/crypto';
import { createTestSchema, requireDocker, startPostgres, type PgContainer, type TestSchema } from '@jeeta/test-kit';
import { createPrismaClient, type PrismaClient } from '../../src/adapters/outbound/persistence/prisma-client';
import { rewrapSecretsCli } from '../../src/composition/cli';

jest.setTimeout(120_000);
const T = DEFAULT_TENANT_ID;
const OLD = `k20261001-aaaaaa:${Buffer.alloc(32, 1).toString('base64')}`;
const NEW = `k20261003-bbbbbb:${Buffer.alloc(32, 2).toString('base64')}`;
const MB = '01900000-0000-7000-8000-0000000000b1';
const aad = (table: string, rowId: string) => ({ tenantId: T, service: 'mail' as const, table, column: 'sealed', rowId });
let pg: PgContainer;
let schema: TestSchema;
let db: PrismaClient;
const dir = mkdtempSync(join(tmpdir(), 'jeeta-mail-rewrap-'));
const file = (name: string, content: string): string => { const p = join(dir, name); writeFileSync(p, content, { mode: 0o400 }); return p; };

beforeAll(async () => {
  await requireDocker();
  pg = await startPostgres();
  schema = await createTestSchema(pg, { service: 'mail', serviceDir: resolve(__dirname, '../..') });
  db = createPrismaClient(schema.runtimeUrl, { max: 2, schema: schema.schema });
  const old = createSecretBox(parseKeyRing(OLD));
  await db.$executeRawUnsafe(`INSERT INTO "mailboxes" ("id", "tenantId", "role", "address", "displayName", "smtpHost", "smtpPort", "smtpSecure", "smtpUser", "imapHost", "imapPort", "imapSecure", "imapUser", "updatedAt")
    VALUES ($1, $2, 'BUSINESS', 'shop@example.org', 'Shop', 'smtp.example.org', 465, true, 'shop', 'imap.example.org', 993, true, 'shop', now())`, MB, T);
  await db.$executeRawUnsafe(`INSERT INTO "mailbox_secrets" ("mailboxId", "tenantId", "sealed", "keyId", "updatedAt") VALUES ($1, $2, $3, 'k20261001-aaaaaa', now())`,
    MB, T, old.seal('{"smtpPassword":"a","imapPassword":"b"}', aad('mailbox_secrets', MB)));
  await db.$executeRawUnsafe(`INSERT INTO "probe_marker_keys" ("tenantId", "kid", "sealed", "active", "receivedAt") VALUES ($1, 'pmk1', $2, true, now())`, T, old.seal('bWFya2Vy', aad('probe_marker_keys', 'pmk1')));
});
afterAll(async () => {
  await db?.$disconnect();
  await schema?.drop();
  await pg?.stop();
});

it('re-seals both columns, moves mailbox_secrets.keyId to the new kid, and verifies', async () => {
  const lines: string[] = [];
  const env = { DATABASE_URL_FILE: file('database_url', schema.runtimeUrl), MAIL_SECRET_KEYS_FILE: file('secret_keys', `${NEW},${OLD}`) };
  expect(await rewrapSecretsCli(['rewrap-secrets'], env, (l) => lines.push(l))).toBe(0);
  expect(await rewrapSecretsCli(['rewrap-secrets', '--verify'], env, (l) => lines.push(l))).toBe(0);
  expect(lines).toEqual(['mailbox_secrets.sealed 1/1', 'probe_marker_keys.sealed 1/1', 'mailbox_secrets.sealed 1/1 opened', 'probe_marker_keys.sealed 1/1 opened']);
  const [row] = await db.$queryRawUnsafe<Array<{ sealed: string; keyId: string }>>(`SELECT "sealed", "keyId" FROM "mailbox_secrets"`);
  expect([createSecretBox(parseKeyRing(NEW)).keyIdOf(row?.sealed ?? ''), row?.keyId]).toEqual(['k20261003-bbbbbb', 'k20261003-bbbbbb']);
});
```

- [ ] **Step 2: Run it and see it fail**

Run from `v2/`: `pnpm --filter @jeeta/mail exec jest --config jest.contract.config.cjs --runInBand test/component/rewrap-secrets.component.spec.ts`
Expected: FAIL — `Cannot find module '../../src/composition/cli'`.

- [ ] **Step 3: Write the command**

`v2/services/mail/src/composition/cli.ts`:

```ts
// v2/services/mail/src/composition/cli.ts — `node dist/composition/cli.js rewrap-secrets [--check|--verify]` (spec §10.2;
// contracts §9.6; plan 14 C14-8): re-seals mail's sealed values under the current key of MAIL_SECRET_KEYS_FILE. The HMAC
// tables (suppressions, erasure_tombstones) are never rewritten: they are looked up under every ring key (D40).
import { z } from 'zod';
import { SystemClock, UuidV7Generator } from '@jeeta/kernel';
import { createSecretBox, parseKeyRing } from '@jeeta/crypto';
import { PgAuditLog, PgConsumedEvents, PgProcessedCommands, PrismaUnitOfWork, REWRAP_USAGE, runRewrapSecrets, type SealedColumn } from '@jeeta/persistence-pg';
import { BaseEnvSchema, DatabaseEnvSchema, loadConfig, readSecretFile } from '@jeeta/platform';
import { createPrismaClient } from '../adapters/outbound/persistence/prisma-client';

/** Contracts §6.2(b): the mailbox credential (AAD row mailboxId; `keyId` names the sealing key) and the probe marker keys. */
export const MAIL_SEALED_COLUMNS: readonly SealedColumn[] = [
  { table: 'mailbox_secrets', column: 'sealed', rowIdSql: '"mailboxId"', shape: 'text', keyIdColumn: 'keyId' },
  { table: 'probe_marker_keys', column: 'sealed', rowIdSql: '"kid"', shape: 'text' },
];

export const MailCliEnvSchema = z.object({ ...DatabaseEnvSchema.shape, TENANT_ID: BaseEnvSchema.shape.TENANT_ID, MAIL_SECRET_KEYS_FILE: z.string().min(1) });

export async function rewrapSecretsCli(argv: readonly string[], env: Record<string, string | undefined> = process.env, print: (line: string) => void = (l) => console.log(l)): Promise<number> {
  const [command, ...args] = argv;
  if (command !== 'rewrap-secrets') { print(REWRAP_USAGE); return 2; }
  const cfg = loadConfig(MailCliEnvSchema, env);
  const prisma = createPrismaClient(readSecretFile(cfg.DATABASE_URL_FILE), { max: cfg.DB_POOL_MAX });
  try {
    const clock = new SystemClock();
    return await runRewrapSecrets(args, {
      db: prisma, uow: new PrismaUnitOfWork(prisma, { consumed: new PgConsumedEvents(prisma), processed: new PgProcessedCommands(prisma), clock }),
      audit: new PgAuditLog(prisma), ids: new UuidV7Generator(clock), clock, tenantId: cfg.TENANT_ID, service: 'mail',
      columns: MAIL_SEALED_COLUMNS, box: createSecretBox(parseKeyRing(readSecretFile(cfg.MAIL_SECRET_KEYS_FILE))), print,
    });
  } finally {
    await prisma.$disconnect();
  }
}

if (require.main === module) {
  rewrapSecretsCli(process.argv.slice(2)).then(
    (code) => process.exit(code),
    (e: unknown) => { console.error(e instanceof Error ? `${e.name}: ${e.message}` : 'rewrap-secrets failed'); process.exit(1); },
  );
}
```

The `mail` image already carries every file of `dist/` (its Dockerfile copies the built package), so `cli.js` is in the
image without a Dockerfile change.

- [ ] **Step 4: Run it and see it pass**

Run from `v2/`: `pnpm --filter @jeeta/mail exec jest --config jest.contract.config.cjs --runInBand test/component/rewrap-secrets.component.spec.ts && pnpm exec tsc -b services/mail`
Expected: `Tests: 1 passed, 1 total` on PostgreSQL 16; `tsc -b` prints nothing.

- [ ] **Step 5: Commit**

```bash
cd .. && git add v2/services/mail/src/composition/cli.ts v2/services/mail/test/component/rewrap-secrets.component.spec.ts \
  && git commit -m "feat(v2-mail): re-seal the mailbox credentials and probe marker keys with rewrap-secrets" && cd v2
```

### Task 12: `monitor` — `node dist/composition/cli.js rewrap-secrets [--check|--verify]`

**Files:**
- Create: `v2/services/monitor/src/composition/cli.ts`
- Test: `v2/services/monitor/test/component/rewrap-secrets.component.spec.ts`

**Interfaces:**
- Consumes: `runRewrapSecrets`, `REWRAP_USAGE`, `SealedColumn`, `ColumnReport`, `RewrapMode` (Task 9); `PrismaUnitOfWork`, `PgAuditLog`, `PgConsumedEvents`, `PgProcessedCommands` from `@jeeta/persistence-pg`; `createSecretBox`, `parseKeyRing`, `SecretBox` from `@jeeta/crypto`; `BaseEnvSchema`, `DatabaseEnvSchema`, `loadConfig`, `readSecretFile` from `@jeeta/platform`; `createPrismaClient(connectionString: string, opts: { max: number; schema?: string }): PrismaClient` (plan 03 Task 2; contracts §9.2, D82); the monitor migrations; `MONITOR_STATE_DIR` and the `state.json` shape (`alertChannels[].{ id, sealed }`, plan 03 part 3); `createTestSchema`, `startPostgres`, `requireDocker` from `@jeeta/test-kit`.
- Produces: `MONITOR_SEALED_COLUMNS` — `alert_channels.sealed` and `probe_secrets.sealed` (row id `id`), plus the read-only check of the sealed channel copies in `state.json`; `MonitorCliEnvSchema` (`DATABASE_URL_FILE`, `DB_POOL_MAX`, `TENANT_ID`, `MONITOR_SECRET_KEYS_FILE`, `MONITOR_STATE_DIR`); `rewrapSecretsCli(argv, env?, print?): Promise<number>`; `stateFileReport(stateDir, tenantId, box, mode)`; the image's `node dist/composition/cli.js rewrap-secrets [--check|--verify]` (C14-8), run with the service's own compose environment (`docker compose run --rm --no-deps -T monitor …`).

- [ ] **Step 1: Write the failing test**

`v2/services/monitor/test/component/rewrap-secrets.component.spec.ts`:

```ts
// v2/services/monitor/test/component/rewrap-secrets.component.spec.ts — the monitor's sealed columns re-sealed on
// PostgreSQL, and the state.json copies counted (--check) and opened (--verify), never written (C14-8).
import { mkdirSync, mkdtempSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { DEFAULT_TENANT_ID } from '@jeeta/contracts';
import { createSecretBox, parseKeyRing } from '@jeeta/crypto';
import { createTestSchema, requireDocker, startPostgres, type PgContainer, type TestSchema } from '@jeeta/test-kit';
import { createPrismaClient, type PrismaClient } from '../../src/adapters/outbound/persistence/prisma-client';
import { rewrapSecretsCli } from '../../src/composition/cli';

jest.setTimeout(120_000);
const T = DEFAULT_TENANT_ID;
const OLD = `k20261001-aaaaaa:${Buffer.alloc(32, 1).toString('base64')}`;
const NEW = `k20261003-bbbbbb:${Buffer.alloc(32, 2).toString('base64')}`;
const CH = '01900000-0000-7000-8000-0000000000c1';
const PS = '01900000-0000-7000-8000-0000000000c2';
const aad = (table: 'alert_channels' | 'probe_secrets', rowId: string) => ({ tenantId: T, service: 'monitor' as const, table, column: 'sealed', rowId });
let pg: PgContainer;
let schema: TestSchema;
let db: PrismaClient;
const dir = mkdtempSync(join(tmpdir(), 'jeeta-monitor-rewrap-'));
const file = (name: string, content: string): string => { const p = join(dir, name); writeFileSync(p, content, { mode: 0o400 }); return p; };
const stateDir = join(dir, 'state');

beforeAll(async () => {
  await requireDocker();
  pg = await startPostgres();
  schema = await createTestSchema(pg, { service: 'monitor', serviceDir: resolve(__dirname, '../..') });
  db = createPrismaClient(schema.runtimeUrl, { max: 2, schema: schema.schema });
  const old = createSecretBox(parseKeyRing(OLD));
  const sealedChannel = old.seal('{"botToken":"t","chatId":"c"}', aad('alert_channels', CH));
  await db.$executeRawUnsafe(`INSERT INTO "alert_channels" ("id", "tenantId", "kind", "enabled", "sealed", "masked", "updatedBy", "updatedAt") VALUES ($1, $2, 'TELEGRAM', true, $3, 'bot x9Qa', '{"kind":"system","id":"monitor:test"}'::jsonb, now())`, CH, T, sealedChannel);
  await db.$executeRawUnsafe(`INSERT INTO "probe_secrets" ("id", "tenantId", "kind", "sealed", "masked", "updatedBy", "updatedAt") VALUES ($1, $2, 'PROBE_MARKER_KEY', $3, 'pmk1', '{"kind":"system","id":"monitor:test"}'::jsonb, now())`, PS, T, old.seal('ring', aad('probe_secrets', PS)));
  mkdirSync(stateDir);
  writeFileSync(join(stateDir, 'state.json'), JSON.stringify({ alertChannels: [{ id: CH, kind: 'TELEGRAM', sealed: sealedChannel }] }));
});
afterAll(async () => {
  await db?.$disconnect();
  await schema?.drop();
  await pg?.stop();
});

it('rewraps the tables, leaves state.json to the running monitor, and reports its stale copy until it is rewritten', async () => {
  const lines: string[] = [];
  const env = { DATABASE_URL_FILE: file('database_url', schema.runtimeUrl), MONITOR_SECRET_KEYS_FILE: file('secret_keys', `${NEW},${OLD}`), MONITOR_STATE_DIR: stateDir };
  const run = (...a: string[]) => rewrapSecretsCli(['rewrap-secrets', ...a], env, (l) => lines.push(l));
  expect(await run()).toBe(0);
  expect(await run('--check')).toBe(3);
  expect(await run('--verify')).toBe(0);
  expect(lines).toEqual([
    'alert_channels.sealed 1/1', 'probe_secrets.sealed 1/1',
    'alert_channels.sealed 0/1 stale', 'probe_secrets.sealed 0/1 stale', 'state.json.alertChannels 1/1 stale',
    'alert_channels.sealed 1/1 opened', 'probe_secrets.sealed 1/1 opened', 'state.json.alertChannels 1/1 opened',
  ]);
  const [row] = await db.$queryRawUnsafe<Array<{ sealed: string }>>(`SELECT "sealed" FROM "alert_channels"`);
  writeFileSync(join(stateDir, 'state.json'), JSON.stringify({ alertChannels: [{ id: CH, kind: 'TELEGRAM', sealed: row?.sealed }] }));   // what the restarted monitor writes
  expect(await run('--check')).toBe(0);
});
```

- [ ] **Step 2: Run it and see it fail**

Run from `v2/`: `pnpm --filter @jeeta/monitor exec jest --config jest.contract.config.cjs --runInBand test/component/rewrap-secrets.component.spec.ts`
Expected: FAIL — `Cannot find module '../../src/composition/cli'`.

- [ ] **Step 3: Write the command**

`v2/services/monitor/src/composition/cli.ts`:

```ts
// v2/services/monitor/src/composition/cli.ts — `node dist/composition/cli.js rewrap-secrets [--check|--verify]` (spec §10.2;
// contracts §9.6; plan 14 C14-8): re-seals alert_channels.sealed and probe_secrets.sealed under the current key of
// MONITOR_SECRET_KEYS_FILE. The copies in state.json belong to the running monitor (it rewrites them from the database
// after its next start, contracts §6.6(b)): this command only reads them, in --check and --verify.
import { readFile } from 'node:fs/promises';
import { join } from 'node:path';
import { z } from 'zod';
import { SystemClock, UuidV7Generator } from '@jeeta/kernel';
import { createSecretBox, parseKeyRing, type SecretBox } from '@jeeta/crypto';
import {
  PgAuditLog, PgConsumedEvents, PgProcessedCommands, PrismaUnitOfWork, REWRAP_USAGE, runRewrapSecrets, type ColumnReport, type RewrapMode, type SealedColumn,
} from '@jeeta/persistence-pg';
import { BaseEnvSchema, DatabaseEnvSchema, loadConfig, readSecretFile } from '@jeeta/platform';
import { createPrismaClient } from '../adapters/outbound/persistence/prisma-client';

/** Contracts §6.6(b): aad {tenantId, 'monitor', <table>, 'sealed', id}. */
export const MONITOR_SEALED_COLUMNS: readonly SealedColumn[] = [
  { table: 'alert_channels', column: 'sealed', rowIdSql: '"id"', shape: 'text' },
  { table: 'probe_secrets', column: 'sealed', rowIdSql: '"id"', shape: 'text' },
];

export const MonitorCliEnvSchema = z.object({
  ...DatabaseEnvSchema.shape, TENANT_ID: BaseEnvSchema.shape.TENANT_ID, MONITOR_SECRET_KEYS_FILE: z.string().min(1),
  MONITOR_STATE_DIR: z.string().min(1).default('/var/lib/jeeta-monitor'),
});

/** The sealed channel copies of state.json, as one report line `state.json.alertChannels`. A missing file has none. */
export async function stateFileReport(stateDir: string, tenantId: string, box: SecretBox, mode: RewrapMode): Promise<ColumnReport[]> {
  if (mode === 'rewrap') return [];
  const r: ColumnReport = { table: 'state.json', column: 'alertChannels', total: 0, stale: 0, rewrapped: 0, skipped: 0, unopenable: 0, opened: 0 };
  const text = await readFile(join(stateDir, 'state.json'), 'utf8').catch(() => null);
  const rows = text === null ? [] : (JSON.parse(text) as { alertChannels?: Array<{ id?: unknown; sealed?: unknown }> }).alertChannels ?? [];
  for (const row of rows) {
    if (typeof row.sealed !== 'string' || typeof row.id !== 'string') continue;
    r.total += 1;
    try {
      if (mode === 'check') { if (box.needsRewrap(row.sealed)) r.stale += 1; continue; }
      box.open(row.sealed, { tenantId, service: 'monitor', table: 'alert_channels', column: 'sealed', rowId: row.id });
      r.opened += 1;
    } catch {
      r.unopenable += 1;
    }
  }
  return [r];
}

export async function rewrapSecretsCli(argv: readonly string[], env: Record<string, string | undefined> = process.env, print: (line: string) => void = (l) => console.log(l)): Promise<number> {
  const [command, ...args] = argv;
  if (command !== 'rewrap-secrets') { print(REWRAP_USAGE); return 2; }
  const cfg = loadConfig(MonitorCliEnvSchema, env);
  const prisma = createPrismaClient(readSecretFile(cfg.DATABASE_URL_FILE), { max: cfg.DB_POOL_MAX });
  try {
    const clock = new SystemClock();
    const box = createSecretBox(parseKeyRing(readSecretFile(cfg.MONITOR_SECRET_KEYS_FILE)));
    return await runRewrapSecrets(args, {
      db: prisma, uow: new PrismaUnitOfWork(prisma, { consumed: new PgConsumedEvents(prisma), processed: new PgProcessedCommands(prisma), clock }),
      audit: new PgAuditLog(prisma), ids: new UuidV7Generator(clock), clock, tenantId: cfg.TENANT_ID, service: 'monitor',
      columns: MONITOR_SEALED_COLUMNS, box, extra: (mode) => stateFileReport(cfg.MONITOR_STATE_DIR, cfg.TENANT_ID, box, mode), print,
    });
  } finally {
    await prisma.$disconnect();
  }
}

if (require.main === module) {
  rewrapSecretsCli(process.argv.slice(2)).then(
    (code) => process.exit(code),
    (e: unknown) => { console.error(e instanceof Error ? `${e.name}: ${e.message}` : 'rewrap-secrets failed'); process.exit(1); },
  );
}
```

The `monitor` image already carries every file of `dist/` (its Dockerfile copies the built package), so `cli.js` is in the
image without a Dockerfile change.

- [ ] **Step 4: Run it and see it pass**

Run from `v2/`: `pnpm --filter @jeeta/monitor exec jest --config jest.contract.config.cjs --runInBand test/component/rewrap-secrets.component.spec.ts && pnpm exec tsc -b services/monitor`
Expected: `Tests: 1 passed, 1 total` on PostgreSQL 16; `tsc -b` prints nothing.

- [ ] **Step 5: Commit**

```bash
cd .. && git add v2/services/monitor/src/composition/cli.ts v2/services/monitor/test/component/rewrap-secrets.component.spec.ts \
  && git commit -m "feat(v2-monitor): re-seal alert channels and probe secrets with rewrap-secrets" && cd v2
```

### Task 13: Four port methods for the host tool — recreate, capture, select, phone restart

**Files:**
- Modify: `v2/deploy/ops/src/application/ports.ts`, `v2/deploy/ops/src/adapters/docker.ts`, `v2/deploy/ops/src/adapters/host-tools.ts`, `v2/deploy/ops/test/unit/fake-machine.ts` (plan 10)
- Test: `v2/deploy/ops/src/adapters/hardening-adapters.spec.ts`

**Interfaces:**
- Consumes: plan 10's `ComposeStack`, `ClusterDb`, `PhoneHost`, `DockerCompose` (its private `compose(tag, args, timeoutMs)`), `DockerClusterDb` (its private `psql(database, sql)`), `SystemdPhoneHost` (`failed(code, what, r)` of `host-tools.ts`), `DiskReleaseStore`, `NodeFileSystem`, `ScriptedRunner`, `sampleManifest`, `FakeMachine`.
- Produces (C14-9): `ComposeStack.recreate(tag, services): Promise<OpsResult<void>>` (`up -d --no-deps --force-recreate --wait --wait-timeout 180 <services…>`), `ComposeStack.runCapture(tag, service, command): Promise<OpsResult<{ code: number; stdout: string }>>` (`run --rm --no-deps -T <service> <command…>`; exit 125–127 — compose or the command could not start — is an `EXIT` error, every other exit code is the command's own answer), `ClusterDb.select(database, sql): Promise<OpsResult<string>>`, `PhoneHost.restart(): Promise<OpsResult<void>>` (`PHONE_RESTART_FAILED`); `FakeMachine` gains `selects`, `captures`, `recreate`, `runCapture`, `select`, `restartPhone` and the two new entries of `asCompose()` / `asPhone()` (call log `compose.recreate <tag> <svc>`, `compose.capture <tag> <svc> <command…>`, `db.select <database>`, `phone.restart`).

- [ ] **Step 1: Write the failing test**

`v2/deploy/ops/src/adapters/hardening-adapters.spec.ts`:

```ts
// v2/deploy/ops/src/adapters/hardening-adapters.spec.ts — the adapter methods plan 14 adds (C14-9): a recreate that gives a
// new instance, a captured one-shot command, a superuser SELECT, a restart of the phone unit. Scripted runner, no Docker.
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { DockerClusterDb, DockerCompose } from './docker';
import { DiskReleaseStore, NodeFileSystem } from './host-files';
import { SystemdPhoneHost } from './host-tools';
import { sampleManifest } from '../../test/unit/fixtures';
import { ScriptedRunner } from '../../test/unit/scripted-runner';

const root = mkdtempSync(path.join(tmpdir(), 'jeeta-ops-hardening-'));
afterAll(() => rmSync(root, { recursive: true, force: true }));
const TAG = 'jeeta2-0.2.0';
mkdirSync(path.join(root, 'releases', TAG), { recursive: true });
writeFileSync(path.join(root, 'releases', TAG, 'release.json'), JSON.stringify(sampleManifest({ tag: TAG })));
const releases = new DiskReleaseStore(new NodeFileSystem(), { releases: path.join(root, 'releases'), current: path.join(root, 'current'), state: path.join(root, 'state.json'), envDir: path.join(root, 'env'), phoneEnv: path.join(root, 'phone.env') }, { uid: -1, gid: -1 });
const paths = { etc: '/etc/jeeta', natsKeys: path.join(root, 'keys'), natsConf: path.join(root, 'nats.conf'), work: path.join(root, 'work') };
const tail = (run: ScriptedRunner, i: number): string => run.calls[i]?.args.slice(9).join(' ') ?? '';

describe('plan 14 adapter methods', () => {
  it('recreate forces a new container and waits; runCapture returns the command\'s own exit code and output', async () => {
    const run = new ScriptedRunner((c) => (c.args.includes('--check') ? { code: 3, stdout: 'operators.twoFactorSecret 1/2 stale\n' } : c.args.includes('missing-bin') ? { code: 127, stderr: 'exec: not found' } : undefined));
    const compose = new DockerCompose(run, releases, paths);
    expect(await compose.recreate(TAG, ['auth'])).toEqual({ ok: true, value: undefined });
    expect(await compose.runCapture(TAG, 'auth', ['node', 'dist/composition/cli.js', 'rewrap-secrets', '--check'])).toEqual({ ok: true, value: { code: 3, stdout: 'operators.twoFactorSecret 1/2 stale\n' } });
    expect(await compose.runCapture(TAG, 'auth', ['missing-bin'])).toMatchObject({ ok: false, error: { code: 'EXIT' } });
    expect([tail(run, 0), tail(run, 1)]).toEqual([
      'up -d --no-deps --force-recreate --wait --wait-timeout 180 auth',
      'run --rm --no-deps -T auth node dist/composition/cli.js rewrap-secrets --check',
    ]);
  });
  it('select runs one statement through psql on the container socket; the phone restarts through systemd', async () => {
    const run = new ScriptedRunner((c) => (c.args[0] === 'ps' ? { stdout: 'pg1\n' } : c.file === 'systemctl' ? { code: 1, stderr: 'unit failed' } : { stdout: '[]\n' }));
    const compose = new DockerCompose(run, releases, paths);
    expect(await new DockerClusterDb(run, compose, releases).select('v2_monitor', 'SELECT 1')).toEqual({ ok: true, value: '[]' });
    expect(run.lines().slice(-1)).toEqual(['exec pg1 psql -U postgres -d v2_monitor -v ON_ERROR_STOP=1 -Atc SELECT 1']);
    const phone = new SystemdPhoneHost(run, new DockerClusterDb(run, compose, releases));
    expect(await phone.restart()).toEqual({ ok: false, error: { code: 'PHONE_RESTART_FAILED', message: 'systemctl restart jeeta-phone exited 1: unit failed' } });
    expect(run.lines('systemctl')).toEqual(['restart jeeta-phone.service']);
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run from `v2/`: `pnpm --filter @jeeta/ops exec jest --config jest.config.cjs src/adapters/hardening-adapters.spec.ts`
Expected: FAIL — `Property 'recreate' does not exist on type 'DockerCompose'` (and `runCapture`, `select`, `restart`).

- [ ] **Step 3: Add the methods**

`v2/deploy/ops/src/application/ports.ts` — three insertions:

1. In `interface ComposeStack`, after `  reloadNats(): Promise<OpsResult<void>>;` insert:

```ts
  /** `up -d --no-deps --force-recreate --wait --wait-timeout 180 <services…>`: a new container (a new instance in the
   *  snapshot) that re-reads its bind-mounted secret files (plan 14, C14-9). */
  recreate(tag: string, services: readonly string[]): Promise<OpsResult<void>>;
  /** `run --rm --no-deps -T <service> <command…>` with its exit code and standard output (plan 14: `rewrap-secrets`). */
  runCapture(tag: string, service: string, command: readonly string[]): Promise<OpsResult<{ code: number; stdout: string }>>;
```

2. In `interface ClusterDb`, after `  pgDump(database: string, toFile: string): Promise<OpsResult<number>>;` insert:

```ts
  /** One read-only statement as the superuser (`psql -Atc`): its unaligned output (plan 14: the alert review, the soak). */
  select(database: string, sql: string): Promise<OpsResult<string>>;
```

3. In `interface PhoneHost`, after `  stop(): Promise<OpsResult<void>>;` insert:

```ts
  /** `systemctl restart jeeta-phone.service` (plan 14: after a key-ring rotation). */
  restart(): Promise<OpsResult<void>>;
```

`v2/deploy/ops/src/adapters/docker.ts` — two insertions:

1. In `class DockerCompose`, after the `reloadNats()` method insert:

```ts
  async recreate(tag: string, services: readonly string[]): Promise<OpsResult<void>> {
    const r = await this.compose(tag, ['up', '-d', '--no-deps', '--force-recreate', '--wait', '--wait-timeout', '180', ...services]);
    return r.code === 0 ? ok(undefined) : failed('UP_FAILED', `recreate ${services.join(',')}`, r);
  }

  /** A non-zero exit is a result here, not an error: the caller reads the command's own exit code. */
  async runCapture(tag: string, service: string, command: readonly string[]): Promise<OpsResult<{ code: number; stdout: string }>> {
    const r = await this.compose(tag, ['run', '--rm', '--no-deps', '-T', service, ...command], 600_000);
    if (r.code === 125 || r.code === 126 || r.code === 127) return failed('EXIT', `${service} ${command[0] ?? ''}`, r);
    return ok({ code: r.code, stdout: r.stdout });
  }
```

2. In `class DockerClusterDb`, before `  async pgDump(database: string, toFile: string): Promise<OpsResult<number>> {` insert:

```ts
  select(database: string, sql: string): Promise<OpsResult<string>> {
    return this.psql(database, sql);
  }

```

`v2/deploy/ops/src/adapters/host-tools.ts` — in `class SystemdPhoneHost`, after the `stop()` method insert:

```ts
  async restart(): Promise<OpsResult<void>> {
    const r = await this.run.run('systemctl', ['restart', 'jeeta-phone.service']);
    return r.code === 0 ? ok(undefined) : failed('PHONE_RESTART_FAILED', 'systemctl restart jeeta-phone', r);
  }
```

`v2/deploy/ops/test/unit/fake-machine.ts` — six edits:

1. After the field `  queries = new Map<string, string>();` insert:

```ts
  /** ClusterDb.select answers: the first key the SQL contains wins (plan 14). */
  selects = new Map<string, string>();
  /** ComposeStack.runCapture answers per `<service> <command…>`: shifted while more than one is left (plan 14). */
  captures = new Map<string, Array<{ code: number; stdout: string }>>();
```

2. After the `reloadNats()` method insert:

```ts
  recreate(tag: string, services: readonly string[]): Promise<OpsResult<void>> {
    if (this.step(`compose.recreate ${tag} ${services.join(',')}`)) return Promise.resolve(fail('UP_FAILED'));
    for (const s of services) this.containerIds.set(s, ++this.seq);
    return Promise.resolve(ok(undefined));
  }
  runCapture(tag: string, service: string, command: readonly string[]): Promise<OpsResult<{ code: number; stdout: string }>> {
    const key = `${service} ${command.join(' ')}`;
    if (this.step(`compose.capture ${tag} ${key}`)) return Promise.resolve(fail('EXIT'));
    const queue = this.captures.get(key) ?? [];
    const next = queue.length > 1 ? queue.shift() : queue[0];
    return Promise.resolve(ok(next ?? { code: 0, stdout: '' }));
  }
```

3. After the `pgDump(…)` method insert:

```ts
  select(database: string, sql: string): Promise<OpsResult<string>> {
    if (this.step(`db.select ${database}`)) return Promise.resolve(fail('PSQL_FAILED'));
    for (const [k, v] of this.selects) if (sql.includes(k)) return Promise.resolve(ok(v));
    return Promise.resolve(ok(''));
  }
```

4. After the `stopPhone()` method insert:
   `  restartPhone(): Promise<OpsResult<void>> { return Promise.resolve(this.step('phone.restart') ? fail('PHONE_RESTART_FAILED') : ok(undefined)); }`
5. In `asPhone()`, replace `stop: () => this.stopPhone() };` with `stop: () => this.stopPhone(), restart: () => this.restartPhone() };`.
6. In `asCompose()`, replace `containerId: (s) => this.containerId(s), reloadNats: () => this.reloadNats() };` with:

```ts
      containerId: (s) => this.containerId(s), reloadNats: () => this.reloadNats(),
      recreate: (t, s) => this.recreate(t, s), runCapture: (t, s, c) => this.runCapture(t, s, c) };
```

- [ ] **Step 4: Run them and see them pass**

Run from `v2/`: `pnpm --filter @jeeta/ops test && pnpm typecheck && pnpm lint`
Expected: every suite passes, `hardening-adapters.spec.ts` with 2 tests (plan 10's suites unchanged); `pnpm typecheck` and `pnpm lint` exit 0.

- [ ] **Step 5: Commit**

```bash
cd .. && git add v2/deploy/ops/src/application/ports.ts v2/deploy/ops/src/adapters/docker.ts v2/deploy/ops/src/adapters/host-tools.ts \
  v2/deploy/ops/test/unit/fake-machine.ts v2/deploy/ops/src/adapters/hardening-adapters.spec.ts \
  && git commit -m "feat(v2-ops): recreate a service, capture a one-shot command, read as the superuser, restart the phone" && cd v2
```

### Task 14: `jeeta-ops secrets rotate` — the key rotation in a safe order

**Files:**
- Create: `v2/deploy/ops/src/application/rotate-key.use-case.ts`, `v2/docs/runbooks/secret-key-rotation.md`
- Test: `v2/deploy/ops/src/application/rotate-key.use-case.spec.ts`

**Interfaces:**
- Consumes: the ports of Task 13 (`ComposeStack.recreate`, `.runCapture`, `PhoneHost.restart`, `PhoneHost.installed`), plan 10's `MonitorClient`, `FileSystem` (`facts`, `readText`, `writeAtomic`), `Random` (`hex`, `base64`), `ReleaseStore.readState`, `SECRET_FILES`, `contentProblem`, `newKeyRing`, `evaluateGreen`, `instancesOf`, `GREEN_WAIT_MS`, `GREEN_POLL_MS`, `JobOutcome`; `Clock`, `Sleeper`, `FakeClock` from `@jeeta/kernel`; `FakeMachine`, `InstantSleeper`, `silentLogger`, `snapshot`, `BOOT_A`, `BOOT_B`, `d` (plan 10's test support); `rewrap-secrets` of Tasks 10–12 inside the images.
- Produces: `ROTATABLE_SERVICES`, `type RotatableService`, `REWRAP_SERVICES = ['auth', 'mail', 'monitor']`, `REWRAP_COMMAND = ['node', 'dist/composition/cli.js', 'rewrap-secrets']`, `REWRAP_CHECK_WAIT_MS = 60_000`, `interface PackageRefresher { logical(); offsite() }` (plan 10's `BackupUseCases` satisfies it), `interface RotateKeyDeps`, `interface RotateReport { service; kid; keysInRing; rewrap; check }`, `class RotateKeyUseCase { execute(service) }` with the errors `NOT_INSTALLED`, `PHONE_NOT_INSTALLED`, `NOT_GREEN_BEFORE`, `SECRETS_INVALID`, `KID_EXISTS`, `PACKAGE_NOT_REFRESHED`, `NOT_GREEN`, `REWRAP_FAILED`, `REWRAP_INCOMPLETE` (C14-8). The CLI wiring is Task 19.

- [ ] **Step 1: Write the failing test**

`v2/deploy/ops/src/application/rotate-key.use-case.spec.ts`:

```ts
// v2/deploy/ops/src/application/rotate-key.use-case.spec.ts — key rotation never leaves a sealed value without its key
// (Review Focus 3): the ring only grows, the off-site package holds the new key before anything seals with it, a failed
// refresh puts the old ring back, a restart that does not turn green stops before any rewrap.
import { FakeClock } from '@jeeta/kernel';
import type { JobOutcome } from '../domain/host-job';
import { d, snapshot, BOOT_A, BOOT_B } from '../../test/unit/fixtures';
import { FakeMachine, InstantSleeper, silentLogger } from '../../test/unit/fake-machine';
import { RotateKeyUseCase, type PackageRefresher } from './rotate-key.use-case';

const KEY1 = `k1:${'B'.repeat(43)}=`;
const KEY0 = `k0:${'C'.repeat(43)}=`;
const NEW = `k20261003-ababab:${'A'.repeat(43)}=`;
const REWRAP = 'node dist/composition/cli.js rewrap-secrets';

function machine(path: string, uid: number) {
  const clock = new FakeClock('2026-10-03T08:00:00.000Z');
  const fm = new FakeMachine(clock);
  fm.state = { v: 1, current: { tag: 'jeeta2-0.2.0', bundleDigest: d('b'), installedAt: '2026-10-01T08:00:00.000Z', phoneRelease: null }, previous: null, lastPruneAt: null };
  fm.files.set(path, { content: `${KEY1},${KEY0}`, facts: { uid, gid: uid, mode: 0o100400, parentMode: 0o40700 } });
  fm.snapshots = [snapshot({ instanceSuffix: '1' }), snapshot({ instanceSuffix: '2', boot: BOOT_B })];
  const outcomes: Record<'logical' | 'offsite', JobOutcome> = { logical: { ok: true }, offsite: { ok: true } };
  const backup: PackageRefresher = {
    logical: () => { fm.calls.push('backup.logical'); return Promise.resolve(outcomes.logical); },
    offsite: () => { fm.calls.push('backup.offsite'); return Promise.resolve(outcomes.offsite); },
  };
  const uc = new RotateKeyUseCase({ compose: fm.asCompose(), phone: fm.asPhone(), monitor: fm, files: fm, random: fm, releases: fm.asReleases(), backup, clock, sleeper: new InstantSleeper(clock), logger: silentLogger });
  return { fm, uc, outcomes, clock };
}
const changes = (calls: readonly string[]): string[] => calls.filter((c) => !c.startsWith('fs.ensureDir'));

describe('jeeta-ops secrets rotate (spec §10.2, contracts §9.6, C14-8)', () => {
  it('auth: new key in front of the old ones, package refreshed first, new instance green, rewrap, then check until clean', async () => {
    const { fm, uc } = machine('/etc/jeeta/secrets/auth/secret_keys', 10110);
    fm.captures.set(`auth ${REWRAP}`, [{ code: 0, stdout: 'operators.twoFactorSecret 1/1\nsigning_keys.privateKeySealed 2/2\n' }]);
    fm.captures.set(`auth ${REWRAP} --check`, [{ code: 3, stdout: 'operators.twoFactorSecret 1/1 stale\n' }, { code: 0, stdout: 'operators.twoFactorSecret 0/1 stale\n' }]);
    const r = await uc.execute('auth');
    expect(r).toEqual({ ok: true, value: { service: 'auth', kid: 'k20261003-ababab', keysInRing: 3, rewrap: ['operators.twoFactorSecret 1/1', 'signing_keys.privateKeySealed 2/2'], check: ['operators.twoFactorSecret 0/1 stale'] } });
    expect(fm.files.get('/etc/jeeta/secrets/auth/secret_keys')).toEqual({ content: `${NEW},${KEY1},${KEY0}`, facts: { uid: 10110, gid: 10110, mode: 0o100400, parentMode: 0o40700 } });
    expect(changes(fm.calls)).toEqual([
      'fs.write /etc/jeeta/secrets/auth/secret_keys 400 10110', 'backup.logical', 'backup.offsite', 'compose.recreate jeeta2-0.2.0 auth',
      `compose.capture jeeta2-0.2.0 auth ${REWRAP}`, `compose.capture jeeta2-0.2.0 auth ${REWRAP} --check`, `compose.capture jeeta2-0.2.0 auth ${REWRAP} --check`,
    ]);
  });

  it('a failed package refresh puts the old ring back and restarts nothing', async () => {
    const { fm, uc, outcomes } = machine('/etc/jeeta/secrets/mail/secret_keys', 10120);
    outcomes.offsite = { ok: false, code: 'RESTIC_FAILED' };
    expect(await uc.execute('mail')).toMatchObject({ ok: false, error: { code: 'PACKAGE_NOT_REFRESHED' } });
    expect(fm.files.get('/etc/jeeta/secrets/mail/secret_keys')?.content).toBe(`${KEY1},${KEY0}`);
    expect(changes(fm.calls)).toEqual(['fs.write /etc/jeeta/secrets/mail/secret_keys 400 10120', 'backup.logical', 'backup.offsite', 'fs.write /etc/jeeta/secrets/mail/secret_keys 400 10120']);
  });

  it('a service that does not come back green stops the rotation before any rewrap; the grown ring stays', async () => {
    const { fm, uc } = machine('/etc/jeeta/secrets/auth/secret_keys', 10110);
    fm.snapshots = [snapshot({ instanceSuffix: '1' }), snapshot({ instanceSuffix: '2', notGreen: ['auth'] })];
    expect(await uc.execute('auth')).toMatchObject({ ok: false, error: { code: 'NOT_GREEN' } });
    expect(fm.calls.some((c) => c.startsWith('compose.capture'))).toBe(false);
    expect(fm.files.get('/etc/jeeta/secrets/auth/secret_keys')?.content).toBe(`${NEW},${KEY1},${KEY0}`);
  });

  it('a rewrap that cannot open a value fails loudly; a check that stays stale past a minute fails too', async () => {
    const one = machine('/etc/jeeta/secrets/auth/secret_keys', 10110);
    one.fm.captures.set(`auth ${REWRAP}`, [{ code: 1, stdout: 'operators.twoFactorSecret 0/1 unopenable 1\n' }]);
    expect(await one.uc.execute('auth')).toEqual({ ok: false, error: { code: 'REWRAP_FAILED', message: 'auth rewrap-secrets exited 1: operators.twoFactorSecret 0/1 unopenable 1' } });
    const two = machine('/etc/jeeta/secrets/auth/secret_keys', 10110);
    two.fm.captures.set(`auth ${REWRAP} --check`, [{ code: 3, stdout: 'refresh_tokens.successorSealed 1/4 stale\n' }]);
    expect(await two.uc.execute('auth')).toMatchObject({ ok: false, error: { code: 'REWRAP_INCOMPLETE' } });
    expect(two.fm.calls.filter((c) => c.endsWith('--check')).length).toBe(31);
  });

  it('monitor is recreated a second time after the rewrap, so state.json is rewritten from the database', async () => {
    const { fm, uc } = machine('/etc/jeeta/secrets/monitor/secret_keys', 10160);
    fm.snapshots = [snapshot({ boot: BOOT_A }), snapshot({ boot: BOOT_B }), snapshot({ boot: BOOT_B }), snapshot({ boot: '01900000-0000-7000-8000-00000000c001' })];
    expect(await uc.execute('monitor')).toMatchObject({ ok: true });
    expect(changes(fm.calls).filter((c) => c.startsWith('compose.'))).toEqual([
      'compose.recreate jeeta2-0.2.0 monitor', `compose.capture jeeta2-0.2.0 monitor ${REWRAP}`, 'compose.recreate jeeta2-0.2.0 monitor',
      `compose.capture jeeta2-0.2.0 monitor ${REWRAP} --check`,
    ]);
  });

  it('conversation and phone only restart (no sealed columns); the phone through systemd', async () => {
    const conv = machine('/etc/jeeta/secrets/conversation/secret_keys', 10140);
    expect(await conv.uc.execute('conversation')).toMatchObject({ ok: true, value: { rewrap: [], check: [] } });
    expect(conv.fm.calls).toContain('compose.recreate jeeta2-0.2.0 conversation');
    const phone = machine('/etc/jeeta/phone/secrets/secret-keys', 998);
    expect(await phone.uc.execute('phone')).toMatchObject({ ok: false, error: { code: 'PHONE_NOT_INSTALLED' } });
    phone.fm.phoneInstalled = true;
    expect(await phone.uc.execute('phone')).toMatchObject({ ok: true, value: { keysInRing: 3 } });
    expect(changes(phone.fm.calls)).toEqual(['fs.write /etc/jeeta/phone/secrets/secret-keys 400 998', 'backup.logical', 'backup.offsite', 'phone.restart']);
  });

  it('refuses before touching anything: no release, a malformed ring, a service that is already red', async () => {
    const a = machine('/etc/jeeta/secrets/auth/secret_keys', 10110);
    a.fm.state = { ...a.fm.state, current: null };
    expect(await a.uc.execute('auth')).toMatchObject({ ok: false, error: { code: 'NOT_INSTALLED' } });
    const b = machine('/etc/jeeta/secrets/auth/secret_keys', 10110);
    b.fm.files.set('/etc/jeeta/secrets/auth/secret_keys', { content: 'k1:short', facts: { uid: 10110, gid: 10110, mode: 0o100400, parentMode: 0o40700 } });
    expect(await b.uc.execute('auth')).toMatchObject({ ok: false, error: { code: 'SECRETS_INVALID' } });
    const c = machine('/etc/jeeta/secrets/auth/secret_keys', 10110);
    c.fm.snapshots = [snapshot({ notGreen: ['auth'] })];
    expect(await c.uc.execute('auth')).toMatchObject({ ok: false, error: { code: 'NOT_GREEN_BEFORE' } });
    for (const m of [a, b, c]) expect(m.fm.calls.filter((x) => x.startsWith('fs.write'))).toEqual([]);
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run from `v2/`: `pnpm --filter @jeeta/ops exec jest --config jest.config.cjs src/application/rotate-key.use-case.spec.ts`
Expected: FAIL — `Cannot find module './rotate-key.use-case'`.

- [ ] **Step 3: Write the use case and the runbook**

`v2/deploy/ops/src/application/rotate-key.use-case.ts`:

```ts
// v2/deploy/ops/src/application/rotate-key.use-case.ts — `jeeta-ops secrets rotate <service>` (spec §10.2 "Anahtar
// döndürme işi satırları yeni anahtar kimliğine yeniden mühürler ve sayıları kaydeder"; contracts §9.6; C14-8).
// The order keeps every sealed value openable at every moment:
//   1. prepend a new key to the ring file (every old key stays: HMAC rows and not-yet-rewrapped rows need them, D40);
//   2. refresh the off-site secret package (backup logical + offsite) BEFORE anything seals under the new key — a
//      clean-machine restore must hold the key of every sealed value; if that fails the old ring is put back;
//   3. recreate the service (a bind-mounted secret is re-read only by a new container) and wait for it to be green
//      as a new instance;
//   4. auth, mail, monitor: `cli.js rewrap-secrets`, then poll `rewrap-secrets --check` until nothing is stale (the
//      monitor is recreated once more so its state.json copies are rewritten from the database).
import { err, ok, type Clock, type Sleeper } from '@jeeta/kernel';
import type { MonitorSnapshot, ServiceName } from '@jeeta/contracts';
import type { JobOutcome } from '../domain/host-job';
import { contentProblem, newKeyRing, SECRET_FILES, type SecretFileDef } from '../domain/secrets';
import { evaluateGreen, GREEN_POLL_MS, GREEN_WAIT_MS, instancesOf } from '../domain/update-rules';
import { opsError, type ComposeStack, type FileSystem, type Logger, type MonitorClient, type OpsResult, type PhoneHost, type Random, type ReleaseStore } from './ports';

export const ROTATABLE_SERVICES = ['auth', 'mail', 'monitor', 'conversation', 'phone'] as const;
export type RotatableService = (typeof ROTATABLE_SERVICES)[number];
/** The services with sealed columns and so a `rewrap-secrets` (contracts §9.6); conversation and phone only HMAC. */
export const REWRAP_SERVICES: readonly RotatableService[] = ['auth', 'mail', 'monitor'];
export const REWRAP_COMMAND = ['node', 'dist/composition/cli.js', 'rewrap-secrets'] as const;
/** How long `rewrap-secrets --check` may keep finding stale values after the rewrap (the monitor's state.json is
 *  rewritten within a second of its restart, contracts §6.6(b)). */
export const REWRAP_CHECK_WAIT_MS = 60_000;

/** The two backup jobs that put the ring into the off-site secret package (BackupUseCases of plan 10). */
export interface PackageRefresher { logical(): Promise<JobOutcome>; offsite(): Promise<JobOutcome> }

export interface RotateKeyDeps {
  compose: ComposeStack; phone: PhoneHost; monitor: MonitorClient; files: FileSystem; random: Random; releases: ReleaseStore;
  backup: PackageRefresher; clock: Clock; sleeper: Sleeper; logger: Logger;
}
export interface RotateReport { service: RotatableService; kid: string; keysInRing: number; rewrap: string[]; check: string[] }

const ringFile = (service: RotatableService): SecretFileDef => {
  const id = service === 'phone' ? 'phone/secret-keys' : `${service}/secret_keys`;
  const def = SECRET_FILES.find((s) => s.id === id);
  if (def === undefined) throw new Error(`no key ring for ${service}`);
  return def;
};
const linesOf = (stdout: string): string[] => stdout.split('\n').map((l) => l.trim()).filter((l) => l !== '');

export class RotateKeyUseCase {
  constructor(private readonly d: RotateKeyDeps) {}

  async execute(service: RotatableService): Promise<OpsResult<RotateReport>> {
    const { d } = this;
    const tag = (await d.releases.readState()).current?.tag ?? null;
    if (tag === null) return err(opsError('NOT_INSTALLED', 'no release is installed'));
    if (service === 'phone' && !(await d.phone.installed())) return err(opsError('PHONE_NOT_INSTALLED', 'the phone host stack is not installed'));
    const before = await d.monitor.snapshot();
    if (!before.ok) return before;
    const row = before.value.services.find((s) => s.service === service);
    if (row === undefined || !row.green) return err(opsError('NOT_GREEN_BEFORE', `${service} is not green: fix that first (runbook incident-response.md)`));

    // 1. the new ring: a new current key in front of every old one
    const def = ringFile(service);
    const facts = await d.files.facts(def.path);
    const oldRing = (await d.files.readText(def.path))?.replace(/\n$/, '') ?? null;
    if (facts === null || oldRing === null || contentProblem(def, oldRing) !== null) return err(opsError('SECRETS_INVALID', `${def.id}: the current ring is missing or malformed (jeeta-ops secrets check)`));
    const fresh = newKeyRing(d.clock.wallNowIso(), d.random.hex(3), d.random.base64(32));
    const kid = fresh.slice(0, fresh.indexOf(':'));
    const kids = oldRing.split(',').map((e) => e.slice(0, e.indexOf(':')));
    if (kids.includes(kid)) return err(opsError('KID_EXISTS', `${kid} is already in the ring: run the rotation again`));
    const newRing = `${fresh},${oldRing}`;
    if (contentProblem(def, newRing) !== null) return err(opsError('SECRETS_INVALID', `${def.id}: the new ring is malformed`));
    const owner = { mode: 0o400, uid: facts.uid, gid: facts.gid };
    await d.files.writeAtomic(def.path, newRing, owner);
    d.logger.info('key ring rotated on disk', { service, kid, keys: kids.length + 1 });

    // 2. the off-site secret package holds the new key before anything is sealed with it
    for (const [name, job] of [['backup-logical', () => d.backup.logical()], ['backup-offsite', () => d.backup.offsite()]] as const) {
      const outcome = await job();
      if (!outcome.ok) {
        await d.files.writeAtomic(def.path, oldRing, owner);
        return err(opsError('PACKAGE_NOT_REFRESHED', `${name} failed (${outcome.code}): the old ring is back and nothing changed (runbook backup-and-restore.md §2)`));
      }
    }

    // 3. a new instance of the service reads the new ring
    const restarted = await this.restart(tag, service, before.value);
    if (!restarted.ok) return restarted;
    if (!REWRAP_SERVICES.includes(service)) return ok({ service, kid, keysInRing: kids.length + 1, rewrap: [], check: [] });

    // 4. re-seal, then confirm nothing is left under an old key
    const rewrap = await d.compose.runCapture(tag, service, REWRAP_COMMAND);
    if (!rewrap.ok) return rewrap;
    if (rewrap.value.code !== 0) {
      return err(opsError('REWRAP_FAILED', `${service} rewrap-secrets exited ${rewrap.value.code}: ${linesOf(rewrap.value.stdout).join('; ').slice(0, 400)}`));
    }
    if (service === 'monitor') {
      const again = await d.monitor.snapshot();
      if (!again.ok) return again;
      const r = await this.restart(tag, service, again.value);
      if (!r.ok) return r;
    }
    const deadline = d.clock.monotonicMs() + REWRAP_CHECK_WAIT_MS;
    for (;;) {
      const check = await d.compose.runCapture(tag, service, [...REWRAP_COMMAND, '--check']);
      if (!check.ok) return check;
      if (check.value.code === 0) return ok({ service, kid, keysInRing: kids.length + 1, rewrap: linesOf(rewrap.value.stdout), check: linesOf(check.value.stdout) });
      if (check.value.code !== 3 || d.clock.monotonicMs() + GREEN_POLL_MS > deadline) {
        return err(opsError('REWRAP_INCOMPLETE', `${service} rewrap-secrets --check exited ${check.value.code}: ${linesOf(check.value.stdout).join('; ').slice(0, 400)}`));
      }
      await d.sleeper.sleep(GREEN_POLL_MS);
    }
  }

  private async restart(tag: string, service: RotatableService, before: MonitorSnapshot): Promise<OpsResult<void>> {
    const { d } = this;
    const r = service === 'phone' ? await d.phone.restart() : await d.compose.recreate(tag, [service]);
    if (!r.ok) return r;
    const was = instancesOf(before);
    const targets = [{ service: service as ServiceName, instanceBefore: was.instances[service as ServiceName] ?? null }];
    const deadline = d.clock.monotonicMs() + GREEN_WAIT_MS;
    for (;;) {
      const snap = await d.monitor.snapshot();
      if (snap.ok && evaluateGreen(snap.value, targets, was.boot).length === 0) return ok(undefined);
      if (d.clock.monotonicMs() + GREEN_POLL_MS > deadline) {
        return err(opsError('NOT_GREEN', `${service} did not turn green as a new instance within ${GREEN_WAIT_MS / 1000} s; the ring keeps every old key, so nothing is lost (runbook secret-key-rotation.md §4)`));
      }
      await d.sleeper.sleep(GREEN_POLL_MS);
    }
  }
}
```

`v2/docs/runbooks/secret-key-rotation.md`:

````markdown
# Runbook: secret-box key rotation (sır kutusu anahtarı döndürme)

Spec §10.2 ("Anahtar döndürme işi satırları yeni anahtar kimliğine yeniden mühürler ve sayıları kaydeder"), §12.8;
contracts §9.6 with plan 14 C14-8. Owner: the operator. `jc` is the helper of `daily-check.md` §0.

**When:** once a year for each of `auth`, `mail`, `monitor`, `conversation`, `phone`; at once when a key may have
left the machine (a lost backup disk, a lost copy of the offline age key, a laptop that held the secret package);
after a clean-machine drill that restored the real keys onto a machine that is then wiped (`clean-machine-drill.md`).

## 1. Before you start

- Console → **Canlı pano**: every ring green, no open incident.
- `sudo jeeta-ops status`: no `pending` line; `backup-offsite` ok within the hour. The rotation needs working backups:
  the new key must reach the off-site secret package before anything is sealed with it.
- One service at a time, never during an update or a drill.

## 2. Rotate one service

```bash
sudo jeeta-ops secrets rotate auth
```

It prints, when everything went well:

```text
rotated auth: current key k20261003-1a2b3c, 3 keys in the ring
operators.twoFactorSecret 1/1
two_factor_challenges.pendingSecret 0/0
refresh_tokens.successorSealed 2/2
signing_keys.privateKeySealed 2/2
processed_commands.response 0/0
operators.twoFactorSecret 0/1 stale
…
```

What it did, in this order: refused unless the service was green; wrote the ring file with a new current key in front
of every old one (same owner, mode 0400); ran `backup logical` and `backup offsite`, so the encrypted secret package
off the machine holds the new key; recreated the service's container (a new container reads the new file) and waited
up to 180 s for it to be green again; re-sealed every sealed value under the new key (`rewrap-secrets`; one audit row
`SECRETS_REWRAPPED` with the counts); for the monitor, recreated it once more so its `state.json` copies are rewritten;
then checked that nothing is left under an old key (`… 0/<n> stale` on every line).

Then the others, one by one: `mail`, `monitor`, `conversation`, `phone`. `conversation` and `phone` only restart: they
keep no sealed column, only HMACs, which every key of the ring keeps finding.

## 3. Check

```bash
sudo jeeta-ops secrets check            # secrets OK
jc run --rm --no-deps -T auth node dist/composition/cli.js rewrap-secrets --verify    # every line "<n>/<n> opened", exit 0
```

The same `--verify` exists for `mail` and `monitor`. Log in to the console once after rotating `auth` (sessions survive
the rotation; the TOTP secret is re-sealed, not changed).

Record each rotation in `docs/v2/drills/<YYYY-MM-DD>-key-rotation.md`: the service, the new kid, the printed lines (table
names and counts only).

## 4. If it stops

| It says | State of the machine | Do |
|---|---|---|
| `NOT_GREEN_BEFORE` | nothing changed | fix the service first (`incident-response.md`), then run again |
| `PACKAGE_NOT_REFRESHED` | the old ring is back; nothing changed | fix the backup (`backup-and-restore.md` §2), run again |
| `NOT_GREEN` | the ring holds the new key in front of every old one; the new container did not turn green | `jc logs --tail 200 <svc>`; fix the cause; `jc up -d --no-deps --force-recreate --wait <svc>`; then `jc run --rm --no-deps -T <svc> node dist/composition/cli.js rewrap-secrets` and `… --check` (exit 0). Do not run `secrets rotate` again: that adds yet another key |
| `REWRAP_FAILED … unopenable <n>` | the values that did not open are untouched | a value is sealed under a key that is no longer in the ring (the ring was edited by hand). Take the ring from the last good secret package (`backup-and-restore.md` §5 shows how to open it on a spare machine), append the missing `<kid>:<base64>` entry at the end of today's ring with `sudo install -o "$(stat -c %u /etc/jeeta/secrets/<svc>)" -g "$(stat -c %g /etc/jeeta/secrets/<svc>)" -m 0400 <file> /etc/jeeta/secrets/<svc>/secret_keys`, `jc up -d --no-deps --force-recreate --wait <svc>`, run `rewrap-secrets` again |
| `REWRAP_INCOMPLETE` | most values re-sealed | run `jc run --rm --no-deps -T <svc> node dist/composition/cli.js rewrap-secrets` once more, then `--check`; for the monitor, a stale `state.json.alertChannels` line clears after `jc up -d --no-deps --force-recreate --wait monitor` |
| nothing printed: the terminal closed, Ctrl-C, the machine lost power | the ring on disk may already hold the new key while the off-site package does not: the next restart of that service would seal with a key no backup holds | **first**, before anything else restarts: `sudo jeeta-ops backup logical && sudo jeeta-ops backup offsite` (both ok); then `sudo jeeta-ops secrets rotate <svc>` again — the ring grows by one more key, and the run finishes the recreate, the re-seal and the check |

## 5. Never remove a key

A ring only grows. The HMAC rows (mail's suppressions and erasure tombstones, conversation's erasure log, the phone's
thread tombstones) cannot be recomputed — their input was erased — and are matched under every key of the ring (D40).
A long ring costs nothing; a removed key loses an erasure.
````

- [ ] **Step 4: Run it and see it pass**

Run from `v2/`: `pnpm --filter @jeeta/ops exec jest --config jest.config.cjs src/application/rotate-key.use-case.spec.ts && pnpm typecheck && pnpm lint`
Expected: `Tests: 7 passed, 7 total`; `pnpm typecheck` and `pnpm lint` exit 0.

- [ ] **Step 5: Commit**

```bash
cd .. && git add v2/deploy/ops/src/application/rotate-key.use-case.ts v2/deploy/ops/src/application/rotate-key.use-case.spec.ts v2/docs/runbooks/secret-key-rotation.md \
  && git commit -m "feat(v2-ops): rotate a service's key ring without ever leaving a sealed value without its key" && cd v2
```

### Task 15: `jeeta-ops alert-review` — tuning from real incidents, never relaxing a P1

**Files:**
- Create: `v2/deploy/ops/src/domain/alert-review.ts`, `v2/deploy/ops/src/application/alert-review.use-case.ts`, `v2/docs/runbooks/alert-tuning.md`
- Test: `v2/deploy/ops/src/domain/alert-review.spec.ts`, `v2/deploy/ops/src/application/alert-review.use-case.spec.ts`

**Interfaces:**
- Consumes: `ClusterDb.select` (Task 13); the monitor's tables `incidents`, `alerts`, `check_transitions` (contracts §6.6(b), plan 03 Task 2; read as the cluster superuser over the container socket, plan 10); `DEFAULT_TENANT_ID` and `checkCatalogEntry(checkId): CheckCatalogEntry | null` (contracts §8.11, `v2/libs/contracts/src/checks.ts`) from `@jeeta/contracts`; `zod`.
- Produces: `ReviewDataSchema`, `type ReviewData`, `REVIEW_RULES`, `type FindingCode`, `type FindingAction = 'TUNE' | 'INVESTIGATE' | 'FIX_CHANNEL'`, `interface Finding`, `interface ReviewReport`, `reviewAlerts(data, window)`, `renderAlertReview(report)`, `isIsoInstant(s)`, `alertReviewSql(tenantId, since, until)`; `class AlertReviewUseCase { execute({ since, until }) }` (errors `BAD_WINDOW`, `REVIEW_UNREADABLE`). The CLI wiring is Task 19.

The query was run on PostgreSQL 16.15 against plan 03's DDL of the three tables while this plan was written (one JSON
document; a second tenant's rows and the free-text columns stayed out).

- [ ] **Step 1: Write the failing tests**

`v2/deploy/ops/src/domain/alert-review.spec.ts`:

```ts
// v2/deploy/ops/src/domain/alert-review.spec.ts — Review Focus 5: the review never proposes relaxing a P1 and never
// reads customer data. Synthetic history only.
import { alertReviewSql, renderAlertReview, reviewAlerts, type ReviewData } from './alert-review';

const W = { since: '2026-10-01T00:00:00.000Z', until: '2026-10-04T00:00:00.000Z' };
const at = (h: number, m = 0): string => new Date(Date.parse(W.since) + h * 3_600_000 + m * 60_000).toISOString();
const inc = (id: string, rootCheckId: string, severity: 'P1' | 'P2' | 'P3', openedH: number, resolvedMin: number | null, ackedMin: number | null = null): ReviewData['incidents'][number] => ({
  id, rootCheckId, severity, state: resolvedMin === null ? 'OPEN' : 'RESOLVED', reasonCode: 'DOWN', openedAt: at(openedH),
  ackedAt: ackedMin === null ? null : at(openedH, ackedMin), resolvedAt: resolvedMin === null ? null : at(openedH, resolvedMin),
});
const downs = (checkId: string, hours: number[]): ReviewData['transitions'] => hours.map((h) => ({ checkId, toState: 'down' as const, at: at(h) }));
const empty: ReviewData = { incidents: [], alerts: [], transitions: [] };

describe('reviewAlerts (spec §12.8 "alarm ayarı", C14-9)', () => {
  it('flapping: a P2 check may be tuned, a P1 check — by its incidents or by the check catalog — is never relaxed', () => {
    const IMAP = 'mail.imap-session:01900000-0000-7000-8000-0000000000b1';          // P1 in CHECK_CATALOG; no incident in the window
    const data: ReviewData = {
      ...empty,
      incidents: [inc('i-p1', 'phone.device', 'P1', 1, 3, 1), inc('i-p2', 'mail.imap-idle', 'P2', 1, 3)],
      transitions: [...downs('phone.device', [1, 2, 3, 4, 5, 6]), ...downs('mail.imap-idle', [1, 2, 3, 4, 5, 6]), ...downs(IMAP, [1, 2, 3, 4, 5, 6]), ...downs('agent.llm', [1, 30, 60])],
    };
    const r = reviewAlerts(data, W);
    expect(r.findings.filter((f) => f.code === 'FLAPPING')).toEqual([
      { code: 'FLAPPING', subject: 'mail.imap-idle', count: 6, action: 'TUNE', ids: [] },
      { code: 'FLAPPING', subject: IMAP, count: 6, action: 'INVESTIGATE', ids: [] },
      { code: 'FLAPPING', subject: 'phone.device', count: 6, action: 'INVESTIGATE', ids: [] },
    ]);
    expect(r.findings.some((f) => f.action === 'TUNE' && data.incidents.some((i) => i.severity === 'P1' && i.rootCheckId === f.subject))).toBe(false);
  });

  it('short unacknowledged incidents, a stale P2, an unacknowledged P1, failed and undelivered alerts, attention volume', () => {
    const data: ReviewData = {
      incidents: [inc('s1', 'gateway.tunnel', 'P2', 1, 2), inc('s2', 'gateway.tunnel', 'P2', 5, 4), inc('s3', 'gateway.tunnel', 'P2', 9, 1),
        inc('l1', 'monitor.disk', 'P2', 2, null), inc('u1', 'conversation.db', 'P1', 10, 40), inc('ok1', 'auth.db', 'P1', 11, 20, 5)],
      alerts: [
        { kind: 'INCIDENT_OPENED', channel: 'TELEGRAM', severity: 'P1', status: 'FAILED', suppressedReason: null, errorCode: 'HTTP_401', incidentId: 'u1', createdAt: at(10) },
        { kind: 'INCIDENT_OPENED', channel: 'EMAIL', severity: 'P1', status: 'SUPPRESSED', suppressedReason: 'NOT_CONFIGURED', errorCode: null, incidentId: 'u1', createdAt: at(10) },
        ...Array.from({ length: 21 }, (_, i) => ({ kind: 'ATTENTION', channel: 'TELEGRAM', severity: null, status: 'SENT' as const, suppressedReason: null, errorCode: null, incidentId: null, createdAt: at(30, i) })),
      ],
      transitions: [],
    };
    const r = reviewAlerts(data, W);
    expect(r.findings.map((f) => [f.code, f.subject, f.count, f.action, f.ids])).toEqual([
      ['NOISY_SHORT', 'gateway.tunnel', 3, 'TUNE', ['s1', 's2', 's3']],
      ['LONG_OPEN_P2', 'monitor.disk', 1, 'INVESTIGATE', ['l1']],
      ['UNACKED_P1', 'conversation.db', 1, 'FIX_CHANNEL', ['u1']],
      ['CHANNEL_FAILURES', 'TELEGRAM:HTTP_401', 1, 'FIX_CHANNEL', []],
      ['P1_NOT_DELIVERED', 'EMAIL:NOT_CONFIGURED', 1, 'FIX_CHANNEL', ['u1']],
      ['ATTENTION_VOLUME', '2026-10-02', 21, 'INVESTIGATE', []],
    ]);
    expect(r.incidents).toEqual({ P1: 2, P2: 4, P3: 0 });
    expect(r.alerts).toEqual({ SENT: 21, FAILED: 1, SUPPRESSED: 1 });
    const md = renderAlertReview(r);
    expect(md).toContain('| UNACKED_P1 | conversation.db | 1 | FIX_CHANNEL | u1 |');
    expect(renderAlertReview(reviewAlerts(empty, W))).toContain('No findings: nothing to tune.');
  });

  it('the query reads codes and ids of one tenant and window only, never customer fields, and refuses a forged window', () => {
    const sql = alertReviewSql('01900000-0000-7000-8000-000000000001', W.since, W.until);
    expect(sql).not.toMatch(/conversationId|ackNote|"detail"|providerMessageId|"cause"/);
    expect(sql).toContain(`"tenantId" = '01900000-0000-7000-8000-000000000001' AND "openedAt" >= '${W.since}'`);
    expect(() => alertReviewSql('01900000-0000-7000-8000-000000000001', "2026-10-01T00:00:00Z' OR '1'='1", W.until)).toThrow('bad window');
  });
});
```

`v2/deploy/ops/src/application/alert-review.use-case.spec.ts`:

```ts
// v2/deploy/ops/src/application/alert-review.use-case.spec.ts
import { FakeClock } from '@jeeta/kernel';
import { FakeMachine } from '../../test/unit/fake-machine';
import { AlertReviewUseCase } from './alert-review.use-case';

describe('AlertReviewUseCase', () => {
  it('reads the monitor database once and reviews what it printed; refuses a bad window and an unreadable answer', async () => {
    const fm = new FakeMachine(new FakeClock());
    fm.selects.set('json_build_object', JSON.stringify({ incidents: [], alerts: [{ kind: 'TEST', channel: 'NTFY', severity: null, status: 'SENT', suppressedReason: null, errorCode: null, incidentId: null, createdAt: '2026-10-02T10:00:00.000Z' }], transitions: [] }));
    const uc = new AlertReviewUseCase({ db: fm });
    expect(await uc.execute({ since: '2026-10-01T00:00:00Z', until: '2026-10-03T00:00:00Z' })).toMatchObject({ ok: true, value: { alerts: { SENT: 1, FAILED: 0, SUPPRESSED: 0 }, findings: [] } });
    expect(fm.calls).toEqual(['db.select v2_monitor']);
    expect(await uc.execute({ since: '2026-10-03T00:00:00Z', until: '2026-10-01T00:00:00Z' })).toMatchObject({ ok: false, error: { code: 'BAD_WINDOW' } });
    fm.selects.set('json_build_object', '{"incidents": "x"}');
    expect(await uc.execute({ since: '2026-10-01T00:00:00Z', until: '2026-10-03T00:00:00Z' })).toMatchObject({ ok: false, error: { code: 'REVIEW_UNREADABLE' } });
  });
});
```

- [ ] **Step 2: Run them and see them fail**

Run from `v2/`: `pnpm --filter @jeeta/ops exec jest --config jest.config.cjs src/domain/alert-review.spec.ts src/application/alert-review.use-case.spec.ts`
Expected: FAIL — `Cannot find module './alert-review'` and `'./alert-review.use-case'`.

- [ ] **Step 3: Write the rules, the use case and the runbook**

`v2/deploy/ops/src/domain/alert-review.ts`:

```ts
// v2/deploy/ops/src/domain/alert-review.ts — the alert review of spec §12.8 "alarm ayarı" (plan 14, C14-9): what the
// monitor's history says about its own alarms over a window, as findings with a fixed action. Pure. The rule that
// matters most: a P1 is never proposed for relaxing — a noisy P1 is a cause to find, not a threshold to raise.
import { z } from 'zod';
import { checkCatalogEntry } from '@jeeta/contracts';

const Iso = z.string();
export const ReviewDataSchema = z.object({
  incidents: z.array(z.object({
    id: z.string(), rootCheckId: z.string(), severity: z.enum(['P1', 'P2', 'P3']), state: z.enum(['OPEN', 'ACKED', 'RESOLVED']),
    reasonCode: z.string(), openedAt: Iso, ackedAt: Iso.nullable(), resolvedAt: Iso.nullable(),
  })),
  alerts: z.array(z.object({
    kind: z.string(), channel: z.string(), severity: z.string().nullable(), status: z.enum(['SENT', 'FAILED', 'SUPPRESSED']),
    suppressedReason: z.string().nullable(), errorCode: z.string().nullable(), incidentId: z.string().nullable(), createdAt: Iso,
  })),
  transitions: z.array(z.object({ checkId: z.string(), toState: z.enum(['up', 'down', 'unknown']), at: Iso })),
});
export type ReviewData = z.infer<typeof ReviewDataSchema>;

/** Decided (plan 14): six downs of one check inside 24 h is flapping; a P2/P3 incident resolved inside 5 minutes, three
 *  times for one check, is noise; a P2 open longer than a day is stale; a P1 nobody acknowledged within 15 minutes means
 *  the alarm did not reach the owner; more than 20 attention alerts in a day is a volume problem. */
export const REVIEW_RULES = { flapDowns: 6, flapWindowMs: 86_400_000, shortMs: 300_000, shortRepeats: 3, longOpenMs: 86_400_000, p1AckMs: 900_000, attentionPerDay: 20 } as const;

export type FindingCode = 'FLAPPING' | 'NOISY_SHORT' | 'LONG_OPEN_P2' | 'UNACKED_P1' | 'CHANNEL_FAILURES' | 'P1_NOT_DELIVERED' | 'ATTENTION_VOLUME';
/** TUNE: a threshold or debounce of the check catalog may be raised (a release, contracts §6.6(h)); INVESTIGATE: find
 *  and fix the cause, the alarm stays as it is; FIX_CHANNEL: an alert channel is broken or missing. */
export type FindingAction = 'TUNE' | 'INVESTIGATE' | 'FIX_CHANNEL';
export interface Finding { code: FindingCode; subject: string; count: number; action: FindingAction; ids: string[] }
export interface ReviewReport {
  since: string; until: string;
  incidents: { P1: number; P2: number; P3: number }; alerts: { SENT: number; FAILED: number; SUPPRESSED: number };
  findings: Finding[];
}

const ms = (iso: string): number => Date.parse(iso);
type Sev = 'P1' | 'P2' | 'P3';
const isSev = (s: string | null | undefined): s is Sev => s === 'P1' || s === 'P2' || s === 'P3';
/** The worst severity of a check: its CHECK_CATALOG row (contracts §8.11, D209 — a P1 check that flapped without ever
 *  opening an incident, e.g. while its parent was down, is still a P1) or any of its incidents in the window; null when
 *  neither knows it. */
function severityOf(data: ReviewData, checkId: string): Sev | null {
  const s = [checkCatalogEntry(checkId)?.severity, ...data.incidents.filter((i) => i.rootCheckId === checkId).map((i) => i.severity)].filter(isSev).sort();
  return s[0] ?? null;
}

export function reviewAlerts(data: ReviewData, window: { since: string; until: string }): ReviewReport {
  const R = REVIEW_RULES;
  const findings: Finding[] = [];
  const untilMs = ms(window.until);

  const downs = new Map<string, number[]>();
  for (const t of data.transitions) if (t.toState === 'down') downs.set(t.checkId, [...(downs.get(t.checkId) ?? []), ms(t.at)]);
  for (const [checkId, times] of [...downs].sort(([a], [b]) => a.localeCompare(b))) {
    const sorted = [...times].sort((a, b) => a - b);
    let worst = 0;
    for (let i = 0, j = 0; j < sorted.length; j += 1) {
      while ((sorted[j] ?? 0) - (sorted[i] ?? 0) > R.flapWindowMs) i += 1;
      worst = Math.max(worst, j - i + 1);
    }
    if (worst >= R.flapDowns) findings.push({ code: 'FLAPPING', subject: checkId, count: worst, action: severityOf(data, checkId) === 'P1' ? 'INVESTIGATE' : 'TUNE', ids: [] });
  }

  const short = new Map<string, string[]>();
  for (const i of data.incidents) {
    if (i.resolvedAt !== null && i.ackedAt === null && ms(i.resolvedAt) - ms(i.openedAt) <= R.shortMs) short.set(i.rootCheckId, [...(short.get(i.rootCheckId) ?? []), i.id]);
  }
  for (const [checkId, ids] of [...short].sort(([a], [b]) => a.localeCompare(b))) {
    if (ids.length >= R.shortRepeats) findings.push({ code: 'NOISY_SHORT', subject: checkId, count: ids.length, action: severityOf(data, checkId) === 'P1' ? 'INVESTIGATE' : 'TUNE', ids });
  }

  for (const i of data.incidents) {
    const end = i.resolvedAt === null ? untilMs : ms(i.resolvedAt);
    if (i.severity === 'P2' && end - ms(i.openedAt) > R.longOpenMs) findings.push({ code: 'LONG_OPEN_P2', subject: i.rootCheckId, count: 1, action: 'INVESTIGATE', ids: [i.id] });
    const ackBy = i.ackedAt === null ? end : ms(i.ackedAt);
    if (i.severity === 'P1' && ackBy - ms(i.openedAt) > R.p1AckMs) findings.push({ code: 'UNACKED_P1', subject: i.rootCheckId, count: 1, action: 'FIX_CHANNEL', ids: [i.id] });
  }

  const failed = new Map<string, number>();
  for (const a of data.alerts) if (a.status === 'FAILED') failed.set(`${a.channel}:${a.errorCode ?? 'UNKNOWN'}`, (failed.get(`${a.channel}:${a.errorCode ?? 'UNKNOWN'}`) ?? 0) + 1);
  for (const [subject, count] of [...failed].sort(([a], [b]) => a.localeCompare(b))) findings.push({ code: 'CHANNEL_FAILURES', subject, count, action: 'FIX_CHANNEL', ids: [] });

  const undelivered = data.alerts.filter((a) => a.status === 'SUPPRESSED' && a.severity === 'P1' && (a.suppressedReason === 'NOT_CONFIGURED' || a.suppressedReason === 'DISABLED'));
  if (undelivered.length > 0) {
    findings.push({ code: 'P1_NOT_DELIVERED', subject: [...new Set(undelivered.map((a) => `${a.channel}:${a.suppressedReason ?? ''}`))].sort().join(','), count: undelivered.length, action: 'FIX_CHANNEL', ids: [...new Set(undelivered.map((a) => a.incidentId).filter((x): x is string => x !== null))] });
  }

  const perDay = new Map<string, number>();
  for (const a of data.alerts) if (a.kind === 'ATTENTION' || a.kind === 'ATTENTION_SUMMARY') perDay.set(a.createdAt.slice(0, 10), (perDay.get(a.createdAt.slice(0, 10)) ?? 0) + 1);
  for (const [day, count] of [...perDay].sort()) if (count > R.attentionPerDay) findings.push({ code: 'ATTENTION_VOLUME', subject: day, count, action: 'INVESTIGATE', ids: [] });

  const count = <K extends string>(keys: readonly K[], of: (k: K) => number): Record<K, number> => Object.fromEntries(keys.map((k) => [k, of(k)])) as Record<K, number>;
  return {
    since: window.since, until: window.until,
    incidents: count(['P1', 'P2', 'P3'] as const, (k) => data.incidents.filter((i) => i.severity === k).length),
    alerts: count(['SENT', 'FAILED', 'SUPPRESSED'] as const, (k) => data.alerts.filter((a) => a.status === k).length),
    findings,
  };
}

/** The report as Markdown for the evidence file (docs/v2/drills/<date>-alert-review.md): ids, codes and counts only. */
export function renderAlertReview(r: ReviewReport): string {
  const lines = [
    `# Alert review ${r.since} → ${r.until}`, '',
    `Incidents: P1 ${r.incidents.P1}, P2 ${r.incidents.P2}, P3 ${r.incidents.P3}. Alerts: sent ${r.alerts.SENT}, failed ${r.alerts.FAILED}, suppressed ${r.alerts.SUPPRESSED}.`, '',
  ];
  if (r.findings.length === 0) lines.push('No findings: nothing to tune.');
  else {
    lines.push('| Finding | Subject | Count | Action | Ids |', '|---|---|---|---|---|');
    for (const f of r.findings) lines.push(`| ${f.code} | ${f.subject} | ${f.count} | ${f.action} | ${f.ids.join(' ')} |`);
  }
  return `${lines.join('\n')}\n`;
}

const ISO_RE = /^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(?:\.\d{3})?Z$/;
export const isIsoInstant = (s: string): boolean => ISO_RE.test(s) && !Number.isNaN(Date.parse(s));

/** One statement over the monitor's history (contracts §6.6(b) tables): one JSON document, codes and ids only — never
 *  alerts.conversationId, incidents.ackNote or check_transitions.detail. `since`/`until` are checked ISO instants. */
export function alertReviewSql(tenantId: string, since: string, until: string): string {
  if (!isIsoInstant(since) || !isIsoInstant(until) || !/^[0-9a-f-]{36}$/.test(tenantId)) throw new Error('alertReviewSql: bad window or tenant');
  const t = (col: string): string => `to_char(${col} AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"')`;
  const w = (col: string): string => `"tenantId" = '${tenantId}' AND ${col} >= '${since}' AND ${col} < '${until}'`;
  return `SELECT json_build_object(
  'incidents', coalesce((SELECT json_agg(json_build_object('id', "id", 'rootCheckId', "rootCheckId", 'severity', "severity", 'state', "state", 'reasonCode', "reasonCode", 'openedAt', ${t('"openedAt"')}, 'ackedAt', ${t('"ackedAt"')}, 'resolvedAt', ${t('"resolvedAt"')}) ORDER BY "openedAt") FROM "incidents" WHERE ${w('"openedAt"')}), '[]'::json),
  'alerts', coalesce((SELECT json_agg(json_build_object('kind', "kind", 'channel', "channel", 'severity', "severity", 'status', "status", 'suppressedReason', "suppressedReason", 'errorCode', "errorCode", 'incidentId', "incidentId", 'createdAt', ${t('"createdAt"')}) ORDER BY "createdAt") FROM "alerts" WHERE ${w('"createdAt"')}), '[]'::json),
  'transitions', coalesce((SELECT json_agg(json_build_object('checkId', "checkId", 'toState', "toState", 'at', ${t('"at"')}) ORDER BY "at") FROM "check_transitions" WHERE ${w('"at"')}), '[]'::json)
)`;
}
```

`v2/deploy/ops/src/application/alert-review.use-case.ts`:

```ts
// v2/deploy/ops/src/application/alert-review.use-case.ts — `jeeta-ops alert-review --since <ISO> [--until <ISO>]`
// (spec §12.8 "alarm ayarı"; C14-9): reads the monitor's history as the superuser and prints the findings.
import { err, ok } from '@jeeta/kernel';
import { DEFAULT_TENANT_ID } from '@jeeta/contracts';
import { alertReviewSql, isIsoInstant, reviewAlerts, ReviewDataSchema, type ReviewReport } from '../domain/alert-review';
import { opsError, type ClusterDb, type OpsResult } from './ports';

export class AlertReviewUseCase {
  constructor(private readonly d: { db: ClusterDb }) {}

  async execute(window: { since: string; until: string }): Promise<OpsResult<ReviewReport>> {
    if (!isIsoInstant(window.since) || !isIsoInstant(window.until) || Date.parse(window.since) >= Date.parse(window.until)) {
      return err(opsError('BAD_WINDOW', '--since and --until are ISO instants (2026-10-01T00:00:00Z) and since < until'));
    }
    const raw = await this.d.db.select('v2_monitor', alertReviewSql(DEFAULT_TENANT_ID, window.since, window.until));
    if (!raw.ok) return raw;
    let parsed: unknown;
    try { parsed = JSON.parse(raw.value); } catch { return err(opsError('REVIEW_UNREADABLE', 'the monitor history query printed no JSON')); }
    const data = ReviewDataSchema.safeParse(parsed);
    if (!data.success) return err(opsError('REVIEW_UNREADABLE', 'the monitor history does not have the expected shape'));
    return ok(reviewAlerts(data.data, window));
  }
}
```

`v2/docs/runbooks/alert-tuning.md`:

````markdown
# Runbook: alert tuning from real incidents (alarm ayarı)

Spec §9.3–§9.4 (severities, "asla susturulmaz" for P1), §12.8; plan 14 C14-9. Owner: the operator, weekly for the first
month after go-live, then monthly, and at the end of every soak (`soak-test.md` §4).

## 1. Run the review

```bash
sudo jeeta-ops alert-review --since 2026-10-01T00:00:00Z            # until now
sudo jeeta-ops alert-review --since 2026-10-01T00:00:00Z --until 2026-10-08T00:00:00Z
```

It reads the monitor's incidents, alerts and check transitions of the window (ids, codes, counts — never a message,
an address or a note) and prints a table:

| Finding | What it saw | Action it proposes |
|---|---|---|
| `FLAPPING` | one check went down 6 or more times within 24 h | `TUNE` for a P2/P3 check; `INVESTIGATE` for a P1 check |
| `NOISY_SHORT` | 3 or more incidents of one check resolved within 5 minutes, unacknowledged | `TUNE` (P2/P3) / `INVESTIGATE` (P1) |
| `LONG_OPEN_P2` | a P2 open longer than a day | `INVESTIGATE`: a real problem or a threshold to revisit |
| `UNACKED_P1` | a P1 not acknowledged within 15 minutes | `FIX_CHANNEL`: the alarm did not reach you |
| `CHANNEL_FAILURES` | alerts that failed on a channel, by channel and error code (for example `TELEGRAM:HTTP_401`) | `FIX_CHANNEL`: Kurulum → alarm kanalları → "dene" |
| `P1_NOT_DELIVERED` | a P1 suppressed because a channel was not configured or disabled | `FIX_CHANNEL` |
| `ATTENTION_VOLUME` | more than 20 attention alerts in a day | `INVESTIGATE`: why so many conversations wait for a human |

## 2. Decide

- **A P1 is never relaxed** (spec §9.4: P1 is never silenced). A noisy P1 is a cause to find: the incident page shows
  the root check and what self-healing tried.
- A `TUNE` finding is a proposal, not a change. Write down: the check id, the incidents' ids, what you believe caused
  them, and the change (a longer debounce, a higher threshold, a lower severity). The change is made in the check
  catalog (contracts §6.6(h)) by a normal release (`release-and-update.md`); it is never edited on the machine.
- `FIX_CHANNEL` comes first: an alarm that does not arrive is worse than a noisy one.

## 3. Record

Copy the printed table into `docs/v2/drills/<YYYY-MM-DD>-alert-review.md` with one line per finding saying what you
decided (kept, tuned in release `<tag>`, channel fixed). Ids and codes only (spec §10.6).
````

- [ ] **Step 4: Run them and see them pass**

Run from `v2/`: `pnpm --filter @jeeta/ops exec jest --config jest.config.cjs src/domain/alert-review.spec.ts src/application/alert-review.use-case.spec.ts && pnpm typecheck && pnpm lint`
Expected: `Tests: 4 passed, 4 total`; `pnpm typecheck` and `pnpm lint` exit 0.

- [ ] **Step 5: Commit**

```bash
cd .. && git add v2/deploy/ops/src/domain/alert-review.ts v2/deploy/ops/src/domain/alert-review.spec.ts \
  v2/deploy/ops/src/application/alert-review.use-case.ts v2/deploy/ops/src/application/alert-review.use-case.spec.ts v2/docs/runbooks/alert-tuning.md \
  && git commit -m "feat(v2-ops): review the monitor's alarms over a window and propose tuning that never relaxes a P1" && cd v2
```

### Task 16: `jeeta-ops soak` — the 72-hour soak with its pass criteria and the 8-day adb tail

**Files:**
- Create: `v2/deploy/ops/src/domain/soak.ts`, `v2/deploy/ops/src/application/soak.use-case.ts`, `v2/docs/runbooks/soak-test.md`
- Test: `v2/deploy/ops/src/domain/soak.spec.ts`, `v2/deploy/ops/src/application/soak.use-case.spec.ts`

**Interfaces:**
- Consumes: `MonitorClient.snapshot()` and `MonitorSnapshot` (contracts §6.6(g): `services[].green`, `checks[]` with `monitor.crash-loop`, `monitor.b5-unexplained`, `monitor.b5-overdue`, `monitor.disk` (`usedPct`), `phone.device:<dev>` (`device.state`, and the `recovery.*` metrics of C14-4), `incidents[]`, `probes[]` with `lastRun`, `evidenceAgeMs`, `evidenceP2AfterMs`, `pausedReason`, `dlq.unredriven`); `ClusterDb.select`, `ClusterDb.databases` (Task 13, plan 10); the monitor's tables `incidents` (`id`, `tenantId`, `severity`, `openedAt`) and `probe_runs` (`id`, `tenantId`, `kind`, `depth`, `trigger`, `state`, `failureClass`, `startedAt`) of contracts §6.6(b), `PROBE_TRIGGERS`/`PROBE_RUN_STATES` of §8; the shared `audit_log` (§3.4.1: `actorKind`, `actorId`, `action`, `detail`) of each database; `FileSystem`, `ReleaseStore.readState`; the audit vocabularies of contracts §8 (`MAIL_AUDIT_ACTIONS`, `CONVERSATION_AUDIT_ACTIONS`, `PHONE_AUDIT_ACTIONS`, `MONITOR_AUDIT_ACTIONS`) and the phone's `RECOVERY_RUN` detail `requestedBy` (C14-3); `DEFAULT_TENANT_ID`.
- Produces: `SoakStateSchema`, `SoakSampleSchema`, `SoakHistorySchema`, `type SoakHistory`, `interface SoakExtras { interventions; releaseTagNow; history: SoakHistory | null; reboots: string[] | null }`, `SOAK_SERVICES`, `SOAK_RULES`, `sampleOf(snap | null, atIso)`, `judgeSoak(state, samples, extras, nowIso)` with the criteria `S1-coverage` … `S9-no-intervention` and `adbTail` (`PASS` | `FAIL` | `PENDING` | `NO_PHONE`), `renderSoakReport`, `INTERVENTION_ACTIONS`, `interventionSql`, `soakHistorySql(tenantId, sinceIso, untilIso)`, `rebootsSql(tenantId, sinceIso, untilIso)`, `soakId`, `minuteOf`, `sampleFile`; `class SoakUseCase { current(); start({ hours, tailHours }); sample(): 'NO_SOAK' | 'ENDED' | 'SAMPLED'; report() }` (errors `SOAK_RUNNING`, `BAD_ARGUMENT`, `NO_SOAK`). The CLI and the timer are Task 19.

How the criteria fail closed (Review Focus 4): a minute without a sample, or with the monitor unreachable, is a red
minute; `S1` needs the full 72 hours; an intervention query that fails counts as an intervention; a probe slot with no
finished scheduled run fails `S4`. A sample is one look a minute, so what happens between two looks is read from the
databases by `soak report` (C14-9): every P1 incident opened in the window and every scheduled or retry probe run that
ended `PASSED` or `FAILED` (`v2_monitor`), and every `REBOOT_DEVICE` attempt (`v2_phone`'s `RECOVERY_RUN` audit rows,
C14-3). A P1 that opened and resolved between two samples, or a failed run retried and passed inside one minute, still
counts; when that history cannot be read, `S3` and `S4` fail. `S3` counts the P1 incidents exactly as the monitor
opened them and derives none from the phone's samples: the device-lost grace of spec §10.5 (the monitor pauses
`monitor.device-lost` for at most 180 s while `phone.device` reports `recovery.activeRung` `USB_POWER_CYCLE` or
`REBOOT_DEVICE`, C14-4) is applied before an incident exists, so a ladder power cycle or reboot inside it raises no P1
and the soak has nothing to exclude, while a device-lost P1 after the grace counts. A `DEFERRED` or `ABORTED` run
(customer traffic first, a stop) is neither proof nor failure. Dead letters count every increase between two samples (one that expired out of the
72-hour index while another arrived still counts).

- [ ] **Step 1: Write the failing tests**

`v2/deploy/ops/src/domain/soak.spec.ts`:

```ts
// v2/deploy/ops/src/domain/soak.spec.ts — Review Focus 4: the soak passes only on evidence. Synthetic minutes only.
import type { MonitorSnapshot } from '@jeeta/contracts';
import { snapshot } from '../../test/unit/fixtures';
import { interventionSql, judgeSoak, rebootsSql, renderSoakReport, sampleOf, soakHistorySql, type SoakExtras, type SoakHistory, type SoakSample, type SoakState } from './soak';

const START = '2026-10-05T09:00:00.000Z';
const STATE: SoakState = { v: 1, id: '20261005-0900', startedAt: START, hours: 72, tailHours: 120, releaseTag: 'jeeta2-0.9.0' };
const AFTER = '2026-10-08T09:00:00.000Z';
const minute = (i: number): string => new Date(Date.parse(START) + i * 60_000).toISOString();
/** No intervention, the same release, an empty readable monitor history, no phone database (reboots from the samples). */
const CLEAN: SoakExtras = { interventions: {}, releaseTagNow: 'jeeta2-0.9.0', history: { p1: [], runs: [] }, reboots: null };

/** One green minute: every service green, the e-mail probe run every 20 minutes and passing, the phone ready. */
function green(i: number, over: Partial<SoakSample> = {}): SoakSample {
  const run = Math.floor(i / 20);
  return {
    at: minute(i), up: true, notGreen: [], crashLoop: false, p1: [], dlq: 2, b5Down: [], diskPct: 40 + i / 100_000,
    probes: [{ slot: 'EMAIL-full', pausedReason: null, runId: `run-${run}`, trigger: 'SCHEDULE', runState: 'PASSED', failureClass: null, startedAt: minute(run * 20), ageMs: (i % 20) * 60_000, p2AfterMs: 3_600_000 }],
    phone: { deviceState: 'ready', recovery: 'idle', lastRung: null, lastRungAgeMs: null },
    ...over,
  };
}
const soak = (f: (i: number) => SoakSample, n = 72 * 60): SoakSample[] => Array.from({ length: n }, (_, i) => f(i));
const failing = (v: ReturnType<typeof judgeSoak>): string[] => v.criteria.filter((c) => !c.ok).map((c) => c.id);

describe('judgeSoak (spec B7, §15.2; C14-9)', () => {
  it('72 covered green hours with passing probes and no intervention: PASS; the 8-day adb tail is still pending', () => {
    const v = judgeSoak(STATE, soak((i) => green(i)), CLEAN, AFTER);
    expect([v.verdict, failing(v), v.adbTail]).toEqual(['PASS', [], 'PENDING']);
    expect(renderSoakReport(STATE, v)).toContain('| S4-probes | ok | 216/216 scheduled probe runs passed');
  });

  it('before 72 hours: INCOMPLETE, never PASS; a minute without a sample is not green, so gaps FAIL', () => {
    expect(judgeSoak(STATE, soak((i) => green(i), 60 * 60), CLEAN, '2026-10-07T21:00:00.000Z').verdict).toBe('INCOMPLETE');
    const holes = judgeSoak(STATE, soak((i) => green(i)).filter((_, i) => i % 90 !== 0), CLEAN, AFTER);
    expect([holes.verdict, failing(holes)]).toEqual(['FAIL', ['S1-coverage', 'S2-services']]);
  });

  it('five red minutes (a service not green or the monitor not answering), a crash loop, a P1: FAIL', () => {
    const red = soak((i) => (i < 3 ? green(i, { notGreen: ['mail'] }) : i < 5 ? { ...green(i), up: false, notGreen: ['auth'] } : green(i)));
    expect(failing(judgeSoak(STATE, red, CLEAN, AFTER))).toEqual(['S2-services']);
    expect(failing(judgeSoak(STATE, soak((i) => green(i, { crashLoop: i === 100 })), CLEAN, AFTER))).toEqual(['S2-services']);
    expect(failing(judgeSoak(STATE, soak((i) => green(i, { p1: i === 7 ? ['01900000-0000-7000-8000-0000000000a1'] : [] })), CLEAN, AFTER))).toEqual(['S3-no-p1']);
  });

  it('probes: two system-side failures in a row, evidence older than its P2 bound, or no finished run at all: FAIL', () => {
    const sys = soak((i) => {
      const run = Math.floor(i / 20);
      const g = green(i);
      return run === 5 || run === 6 ? { ...g, probes: g.probes.map((p) => ({ ...p, runState: 'FAILED', failureClass: 'SYSTEM_SIDE' })) } : g;
    });
    expect(failing(judgeSoak(STATE, sys, CLEAN, AFTER))).toEqual(['S4-probes']);
    const old = soak((i) => green(i, { probes: green(i).probes.map((p) => ({ ...p, ageMs: i === 50 ? 3_600_001 : p.ageMs })) }));
    expect(failing(judgeSoak(STATE, old, CLEAN, AFTER))).toEqual(['S4-probes']);
    expect(failing(judgeSoak(STATE, soak((i) => green(i, { probes: [] })), CLEAN, AFTER))).toEqual(['S4-probes']);
  });

  it('B5 down, a new dead letter, a disk that reaches 80 % within 30 days: FAIL', () => {
    expect(failing(judgeSoak(STATE, soak((i) => green(i, { b5Down: i === 9 ? ['monitor.b5-overdue'] : [] })), CLEAN, AFTER))).toEqual(['S5-b5']);
    expect(failing(judgeSoak(STATE, soak((i) => green(i, { dlq: i > 2000 ? 3 : 2 })), CLEAN, AFTER))).toEqual(['S6-dead-letters']);
    // an old dead letter ages out of the 72-hour index while a new one arrives: the count ends where it began, still FAIL
    expect(failing(judgeSoak(STATE, soak((i) => green(i, { dlq: i < 1000 ? 2 : i < 2000 ? 1 : 2 })), CLEAN, AFTER))).toEqual(['S6-dead-letters']);
    expect(failing(judgeSoak(STATE, soak((i) => green(i, { diskPct: 40 + i * 0.003 })), CLEAN, AFTER))).toEqual(['S7-disk']);
  });

  it('what the minute samples cannot see: a P1 between two samples, two system-side failures inside one minute, an unreadable history', () => {
    const all = soak((i) => green(i));
    expect(failing(judgeSoak(STATE, all, { ...CLEAN, history: { p1: ['01900000-0000-7000-8000-0000000000a2'], runs: [] } }, AFTER))).toEqual(['S3-no-p1']);
    const hidden: SoakHistory['runs'] = [
      { id: 'h1', slot: 'EMAIL-full', trigger: 'SCHEDULE', state: 'FAILED', failureClass: 'SYSTEM_SIDE', startedAt: '2026-10-05T10:41:10.000Z' },
      { id: 'h2', slot: 'EMAIL-full', trigger: 'RETRY', state: 'FAILED', failureClass: 'SYSTEM_SIDE', startedAt: '2026-10-05T10:41:40.000Z' },
    ];
    expect(failing(judgeSoak(STATE, all, { ...CLEAN, history: { p1: [], runs: hidden } }, AFTER))).toEqual(['S4-probes']);
    expect(failing(judgeSoak(STATE, all, { ...CLEAN, history: null }, AFTER))).toEqual(['S3-no-p1', 'S4-probes']);
    const deferred = hidden.map((r) => ({ ...r, state: 'DEFERRED', failureClass: null }));       // customer traffic first: neither proof nor failure
    expect(failing(judgeSoak(STATE, all, { ...CLEAN, history: { p1: [], runs: deferred } }, AFTER))).toEqual([]);
  });

  it('a ladder reboot inside the device-lost grace is no P1; a device-lost P1 after the grace still fails S3 (spec §10.5)', () => {
    // minutes 600–602: the ladder rebooted the phone; the phone service is not green while the device is away, and the
    // monitor held monitor.device-lost back (recovery.activeRung REBOOT_DEVICE, at most 180 s), so it opened no P1
    const rebooting = (i: number): Partial<SoakSample> => (i >= 600 && i <= 602
      ? { notGreen: ['phone'], phone: { deviceState: 'absent', recovery: 'waiting', lastRung: 'REBOOT_DEVICE', lastRungAgeMs: (i - 600) * 60_000 + 5_000 } }
      : {});
    const all = soak((i) => green(i, rebooting(i)));
    expect(failing(judgeSoak(STATE, all, CLEAN, AFTER))).toEqual([]);
    expect(failing(judgeSoak(STATE, all, { ...CLEAN, history: { p1: ['01900000-0000-7000-8000-0000000000a3'], runs: [] } }, AFTER))).toEqual(['S3-no-p1']);
  });

  it('reboots come from the phone audit when the phone database can be read: four in a day FAIL, three pass', () => {
    const at = (h: number): string => new Date(Date.parse(START) + h * 3_600_000).toISOString();
    const all = soak((i) => green(i));
    expect(failing(judgeSoak(STATE, all, { ...CLEAN, reboots: [at(1), at(5), at(9), at(13)] }, AFTER))).toEqual(['S8-phone']);
    expect(failing(judgeSoak(STATE, all, { ...CLEAN, reboots: [at(1), at(5), at(9), at(30)] }, AFTER))).toEqual([]);
  });

  it('phone: an unauthorized minute fails the soak and the adb tail; four reboots in a day fail it', () => {
    const lost = judgeSoak(STATE, soak((i) => green(i, { phone: { deviceState: i === 30 ? 'unauthorized' : 'ready', recovery: 'idle', lastRung: null, lastRungAgeMs: null } })), CLEAN, AFTER);
    expect([failing(lost), lost.adbTail]).toEqual([['S8-phone'], 'FAIL']);
    const reboot = (i: number): SoakSample['phone'] => ({ deviceState: 'ready', recovery: 'idle', lastRung: 'REBOOT_DEVICE', lastRungAgeMs: (i % 300) * 60_000 });
    expect(failing(judgeSoak(STATE, soak((i) => green(i, { phone: i < 1200 ? reboot(i) : green(i).phone })), CLEAN, AFTER))).toEqual(['S8-phone']);
    expect(failing(judgeSoak(STATE, soak((i) => green(i, { phone: i < 900 ? reboot(i) : green(i).phone })), CLEAN, AFTER))).toEqual([]);
  });

  it('an operator intervention or a release update during the soak: FAIL', () => {
    expect(failing(judgeSoak(STATE, soak((i) => green(i)), { ...CLEAN, interventions: { 'v2_phone:MANUAL_INPUT': 1 } }, AFTER))).toEqual(['S9-no-intervention']);
    expect(failing(judgeSoak(STATE, soak((i) => green(i)), { ...CLEAN, releaseTagNow: 'jeeta2-0.9.1' }, AFTER))).toEqual(['S9-no-intervention']);
    expect(failing(judgeSoak(STATE, soak((i) => green(i)), { ...CLEAN, interventions: { 'v2_conversation:SENDS_HALTED': 1 } }, AFTER))).toEqual(['S9-no-intervention']);
  });

  it('the 8-day adb tail passes only when 192 covered hours saw no unauthorized phone; no phone on the board says so', () => {
    const all = soak((i) => green(i), 192 * 60);
    expect(judgeSoak(STATE, all, CLEAN, '2026-10-13T09:00:00.000Z').adbTail).toBe('PASS');
    expect(judgeSoak(STATE, soak((i) => green(i, { phone: null })), CLEAN, AFTER).adbTail).toBe('NO_PHONE');
  });
});

describe('sampleOf and the intervention query', () => {
  it('reduces a snapshot to the minute and a missing snapshot to a red minute', () => {
    const base = snapshot({ notGreen: ['agent'] });
    const check = (id: string, state: 'up' | 'down', metrics: Record<string, string | number>): MonitorSnapshot['checks'][number] => ({
      id, reporter: id.startsWith('phone.') ? 'phone' : 'monitor', tier: 'K1', rule: 'condition', severity: 'P2', state, tone: state === 'up' ? 'green' : 'red',
      since: base.at, observedAt: base.at, ageMs: 0, detail: null, metrics, ref: null, badStreak: 0, suppressedBy: null, parentCheckId: null, incidentId: null,
    });
    const snap: MonitorSnapshot = { ...base, checks: [check('monitor.disk', 'up', { usedPct: 41.5 }), check('monitor.b5-overdue', 'down', {}),
      check('phone.device:01900000-0000-7000-8000-0000000000d1', 'up', { 'device.state': 'ready', 'recovery.state': 'idle', 'recovery.lastRung': 'WAKE_SCREEN', 'recovery.lastRungAgeMs': 5000 })] };
    expect(sampleOf(snap, START)).toEqual({
      at: START, up: true, notGreen: ['agent'], crashLoop: false, p1: [], dlq: 0, b5Down: ['monitor.b5-overdue'], diskPct: 41.5, probes: [],
      phone: { deviceState: 'ready', recovery: 'idle', lastRung: 'WAKE_SCREEN', lastRungAgeMs: 5000 },
    });
    expect(sampleOf(null, START)).toMatchObject({ up: false, notGreen: ['auth', 'mail', 'conversation', 'agent', 'phone', 'monitor', 'gateway'] });
  });
  it('asks one database for operator interventions of its own vocabulary in the window', () => {
    expect(interventionSql('v2_monitor', '01900000-0000-7000-8000-000000000001', START, AFTER)).toBe(
      `SELECT "action" || '|' || count(*) FROM "audit_log" WHERE "tenantId" = '01900000-0000-7000-8000-000000000001' AND "at" >= '${START}' AND "at" < '${AFTER}' AND (("actorKind" = 'operator' AND "action" IN ('MAINTENANCE_SET', 'DLQ_REDRIVEN', 'RECOVERY_REQUESTED', 'ALERT_CHANNEL_SET', 'PROBE_MAILBOX_SET'))) GROUP BY "action" ORDER BY 1`);
    expect(interventionSql('v2_phone', '01900000-0000-7000-8000-000000000001', START, AFTER)).toContain(`'DLQ_REDRIVEN')) OR ("action" = 'RECOVERY_RUN' AND "detail"->>'requestedBy' = 'gateway')) GROUP BY`);
    // `jeeta stop-all` on the machine halts sends as the breakglass user (spec §6.3), not as an operator
    expect(interventionSql('v2_conversation', '01900000-0000-7000-8000-000000000001', START, AFTER)).toContain(`'ACCOUNT_AI_DISABLED')) OR ("action" = 'SENDS_HALTED' AND "actorKind" = 'system' AND "actorId" = 'breakglass')) GROUP BY`);
    expect(() => interventionSql('v2_auth', '01900000-0000-7000-8000-000000000001', START, AFTER)).toThrow('bad input');
  });
  it('the history and reboot queries read ids, codes and times of one tenant and window, nothing else', () => {
    const h = soakHistorySql('01900000-0000-7000-8000-000000000001', START, AFTER);
    expect(h).toContain(`FROM "incidents" WHERE "tenantId" = '01900000-0000-7000-8000-000000000001' AND "openedAt" >= '${START}' AND "openedAt" < '${AFTER}' AND "severity" = 'P1'`);
    expect(h).toContain(`AND "trigger" IN ('SCHEDULE', 'RETRY') AND "state" IN ('PASSED', 'FAILED')`);
    expect(h).not.toMatch(/ackNote|"cause"|requestedBy|failureCode|conversationId/);
    expect(rebootsSql('01900000-0000-7000-8000-000000000001', START, AFTER)).toContain(`AND "action" = 'RECOVERY_RUN' AND "detail"->>'rung' = 'REBOOT_DEVICE' ORDER BY 1`);
    expect(() => soakHistorySql('01900000-0000-7000-8000-000000000001', "2026-10-05' OR '1'='1", AFTER)).toThrow('bad input');
  });
});
```

`v2/deploy/ops/src/application/soak.use-case.spec.ts`:

```ts
// v2/deploy/ops/src/application/soak.use-case.spec.ts
import { FakeClock } from '@jeeta/kernel';
import { d, snapshot } from '../../test/unit/fixtures';
import { FakeMachine, silentLogger } from '../../test/unit/fake-machine';
import { SoakUseCase } from './soak.use-case';

function rig() {
  const clock = new FakeClock('2026-10-05T09:00:20.000Z');
  const fm = new FakeMachine(clock);
  fm.state = { v: 1, current: { tag: 'jeeta2-0.9.0', bundleDigest: d('b'), installedAt: '2026-10-01T08:00:00.000Z', phoneRelease: null }, previous: null, lastPruneAt: null };
  fm.snapshots = [snapshot()];
  fm.migrations.set('v2_mail', []);
  fm.migrations.set('v2_monitor', []);
  const uc = new SoakUseCase({ files: fm, monitor: fm, db: fm, releases: fm.asReleases(), clock, logger: silentLogger, dir: '/var/lib/jeeta/soak' });
  return { fm, uc, clock };
}

describe('SoakUseCase (spec B7; C14-9)', () => {
  it('start writes the state once; the timer samples each minute into its own file; a second start is refused', async () => {
    const { fm, uc, clock } = rig();
    expect(await uc.sample()).toBe('NO_SOAK');
    expect(await uc.start({ hours: 72, tailHours: 120 })).toMatchObject({ ok: true, value: { id: '20261005-0900', releaseTag: 'jeeta2-0.9.0' } });
    expect(await uc.start({ hours: 72, tailHours: 120 })).toMatchObject({ ok: false, error: { code: 'SOAK_RUNNING' } });
    expect(await uc.sample()).toBe('SAMPLED');
    await clock.advance(60_000);
    fm.snapshots = ['DOWN'];
    expect(await uc.sample()).toBe('SAMPLED');
    expect(await fm.list('/var/lib/jeeta/soak/20261005-0900/samples')).toEqual(['20261005T0900.json', '20261005T0901.json']);
    expect(JSON.parse(fm.files.get('/var/lib/jeeta/soak/20261005-0900/samples/20261005T0901.json')?.content ?? '')).toMatchObject({ at: '2026-10-05T09:01:00.000Z', up: false });
    expect(fm.calls.filter((c) => c.startsWith('fs.write'))).toEqual([
      'fs.write /var/lib/jeeta/soak/current.json 600 0',
      'fs.write /var/lib/jeeta/soak/20261005-0900/samples/20261005T0900.json 600 0',
      'fs.write /var/lib/jeeta/soak/20261005-0900/samples/20261005T0901.json 600 0',
    ]);
    await clock.advance(192 * 3_600_000);
    expect(await uc.sample()).toBe('ENDED');
  });

  it('report reads every sample, asks only the databases that exist, and counts a failed query as an intervention it cannot rule out', async () => {
    const { fm, uc } = rig();
    await uc.start({ hours: 1, tailHours: 0 });
    fm.selects.set('json_build_object', JSON.stringify({ p1: [], runs: [] }));          // the monitor history (soakHistorySql)
    fm.selects.set("'MAINTENANCE_SET'", 'MAINTENANCE_SET|1');
    expect(await uc.report()).toMatchObject({ ok: true, value: { verdict: { verdict: 'FAIL' } } });
    const r = await uc.report();
    if (!r.ok) throw new Error('report');
    expect(r.value.verdict.criteria.find((c) => c.id === 'S9-no-intervention')?.detail).toBe('v2_monitor:MAINTENANCE_SET 1');
    expect(fm.calls.filter((c) => c.startsWith('db.select'))).toEqual([
      'db.select v2_mail', 'db.select v2_monitor', 'db.select v2_monitor', 'db.select v2_mail', 'db.select v2_monitor', 'db.select v2_monitor',
    ]);
    fm.fail('db.select v2_mail');
    const failed = await uc.report();
    expect(failed.ok && failed.value.verdict.criteria.find((c) => c.id === 'S9-no-intervention')?.detail).toContain('v2_mail:QUERY_FAILED 1');
  });

  it('a monitor history that cannot be read fails S3 and S4; with the phone database the reboots come from its audit', async () => {
    const { fm, uc } = rig();
    await uc.start({ hours: 1, tailHours: 0 });
    fm.selects.set('json_build_object', 'not json');
    const r = await uc.report();
    if (!r.ok) throw new Error('report');
    expect(r.value.verdict.criteria.filter((c) => c.id === 'S3-no-p1' || c.id === 'S4-probes').map((c) => [c.id, c.ok])).toEqual([['S3-no-p1', false], ['S4-probes', false]]);
    fm.migrations.set('v2_phone', []);
    fm.calls.length = 0;
    await uc.report();
    expect(fm.calls.filter((c) => c.startsWith('db.select'))).toEqual(['db.select v2_mail', 'db.select v2_phone', 'db.select v2_monitor', 'db.select v2_monitor', 'db.select v2_phone']);
  });
});
```

- [ ] **Step 2: Run them and see them fail**

Run from `v2/`: `pnpm --filter @jeeta/ops exec jest --config jest.config.cjs src/domain/soak.spec.ts src/application/soak.use-case.spec.ts`
Expected: FAIL — `Cannot find module './soak'` and `'./soak.use-case'`.

- [ ] **Step 3: Write the rules, the use case and the runbook**

`v2/deploy/ops/src/domain/soak.ts`:

```ts
// v2/deploy/ops/src/domain/soak.ts — the 72-hour soak of spec B7 ("72 saatlik bir dayanıklılık testi elle müdahale
// olmadan geçer") with the 8-day adb tail of spec §15.2: one compact sample of the monitor's snapshot per minute, and
// the verdict over them (plan 14, C14-9). Pure. Every criterion fails closed: a minute without a sample is not a green
// minute, and a soak that is not long enough or not covered enough is INCOMPLETE, never PASS (Review Focus 4).
import { z } from 'zod';
import type { MonitorSnapshot } from '@jeeta/contracts';

export const SoakStateSchema = z.object({
  v: z.literal(1), id: z.string().regex(/^\d{8}-\d{4}$/), startedAt: z.iso.datetime(), hours: z.number().int().min(1),
  tailHours: z.number().int().min(0), releaseTag: z.string().nullable(),
});
export type SoakState = z.infer<typeof SoakStateSchema>;

export const SoakSampleSchema = z.object({
  at: z.iso.datetime(), up: z.boolean(), notGreen: z.array(z.string()), crashLoop: z.boolean(),
  p1: z.array(z.string()), dlq: z.number().int(), b5Down: z.array(z.string()), diskPct: z.number().nullable(),
  probes: z.array(z.object({
    slot: z.string(), pausedReason: z.string().nullable(), runId: z.string().nullable(), trigger: z.string().nullable(),
    runState: z.string().nullable(), failureClass: z.string().nullable(), startedAt: z.string().nullable(),
    ageMs: z.number().nullable(), p2AfterMs: z.number(),
  })),
  phone: z.object({ deviceState: z.string().nullable(), recovery: z.string().nullable(), lastRung: z.string().nullable(), lastRungAgeMs: z.number().nullable() }).nullable(),
});
export type SoakSample = z.infer<typeof SoakSampleSchema>;

export const SOAK_SERVICES = ['auth', 'mail', 'conversation', 'agent', 'phone', 'monitor', 'gateway'] as const;
/** Decided (plan 14): 99 % of the minutes sampled; services green ≥ 99.9 % of the sampled minutes (≈ 4 minutes in 72 h);
 *  scheduled probe runs ≥ 99 % passed; the disk does not reach 80 % within 30 days at the soak's rate. */
export const SOAK_RULES = { coverage: 0.99, greenRatio: 0.999, probePassRatio: 0.99, diskLimitPct: 80, diskDays: 30, rebootsPerDay: 3 } as const;

const str = (v: unknown): string | null => (typeof v === 'string' ? v : null);
const num = (v: unknown): number | null => (typeof v === 'number' ? v : null);

/** One minute of the soak, from a snapshot (null when the monitor did not answer: a red minute). */
export function sampleOf(snap: MonitorSnapshot | null, atIso: string): SoakSample {
  if (snap === null) return { at: atIso, up: false, notGreen: [...SOAK_SERVICES], crashLoop: false, p1: [], dlq: 0, b5Down: [], diskPct: null, probes: [], phone: null };
  const check = (id: string) => snap.checks.find((c) => c.id === id);
  const device = snap.checks.find((c) => c.id.startsWith('phone.device:'));
  return {
    at: atIso, up: true,
    notGreen: SOAK_SERVICES.filter((s) => !(snap.services.find((r) => r.service === s)?.green ?? false)),
    crashLoop: check('monitor.crash-loop')?.state === 'down',
    p1: snap.incidents.filter((i) => i.severity === 'P1' && i.state !== 'RESOLVED').map((i) => i.id).sort(),
    dlq: snap.dlq.unredriven,
    b5Down: ['monitor.b5-unexplained', 'monitor.b5-overdue'].filter((id) => check(id)?.state === 'down'),
    diskPct: num(check('monitor.disk')?.metrics['usedPct']),
    probes: snap.probes.filter((p) => p.configured).map((p) => ({
      slot: `${p.kind}-${p.depth}`, pausedReason: p.pausedReason, runId: p.lastRun?.id ?? null, trigger: p.lastRun?.trigger ?? null,
      runState: p.lastRun?.state ?? null, failureClass: p.lastRun?.failureClass ?? null, startedAt: p.lastRun?.startedAt ?? null,
      ageMs: p.evidenceAgeMs, p2AfterMs: p.evidenceP2AfterMs,
    })),
    phone: device === undefined ? null : {
      deviceState: str(device.metrics['device.state']), recovery: str(device.metrics['recovery.state']),
      lastRung: str(device.metrics['recovery.lastRung']), lastRungAgeMs: num(device.metrics['recovery.lastRungAgeMs']),
    },
  };
}

/** What one look a minute cannot see, read from v2_monitor by `soak report` (soakHistorySql): every P1 incident opened in
 *  the window, and every SCHEDULE/RETRY probe run started in it that ended PASSED or FAILED. */
export const SoakHistorySchema = z.object({
  p1: z.array(z.string()),
  runs: z.array(z.object({
    id: z.string(), slot: z.string(), trigger: z.string(), state: z.string(), failureClass: z.string().nullable(), startedAt: z.string(),
  })),
});
export type SoakHistory = z.infer<typeof SoakHistorySchema>;

export interface SoakExtras {
  /** Operator actions that keep the system running, per database (`<db>:<action>` → count) since the start. */
  interventions: Record<string, number>;
  /** The release current now (ops state.json); an update during the soak is an intervention. */
  releaseTagNow: string | null;
  /** The monitor's history over the window; null when it could not be read — S3 and S4 then fail closed. */
  history: SoakHistory | null;
  /** Every REBOOT_DEVICE attempt in the window (v2_phone RECOVERY_RUN audit rows, ISO instants; C14-3 audits failed ones
   *  too); null without a readable phone database — the reboots are then taken from the samples. */
  reboots: string[] | null;
}
export type CriterionId = 'S1-coverage' | 'S2-services' | 'S3-no-p1' | 'S4-probes' | 'S5-b5' | 'S6-dead-letters' | 'S7-disk' | 'S8-phone' | 'S9-no-intervention';
export interface Criterion { id: CriterionId; ok: boolean; detail: string }
export interface SoakVerdict { verdict: 'PASS' | 'FAIL' | 'INCOMPLETE'; criteria: Criterion[]; adbTail: 'PASS' | 'FAIL' | 'PENDING' | 'NO_PHONE'; endsAt: string; tailEndsAt: string }

const MIN = 60_000;
const DAY = 86_400_000;

export function judgeSoak(state: SoakState, samples: readonly SoakSample[], extras: SoakExtras, nowIso: string): SoakVerdict {
  const R = SOAK_RULES;
  const start = Date.parse(state.startedAt);
  const end = start + state.hours * 3_600_000;
  const tailEnd = end + state.tailHours * 3_600_000;
  const inWindow = samples.filter((s) => Date.parse(s.at) >= start && Date.parse(s.at) < end).sort((a, b) => a.at.localeCompare(b.at));
  const minutes = new Set(inWindow.map((s) => s.at.slice(0, 16)));
  const expected = state.hours * 60;
  /** Minutes elapsed so far (all of them once the soak is over): the denominator of every ratio. */
  const elapsed = Math.max(1, Math.floor((Math.min(Date.parse(nowIso), end) - start) / MIN));
  const c: Criterion[] = [];
  const add = (id: CriterionId, ok: boolean, detail: string): void => { c.push({ id, ok, detail }); };

  const covered = minutes.size / expected;
  add('S1-coverage', Date.parse(nowIso) >= end && covered >= R.coverage, `${minutes.size}/${expected} minutes sampled (${(covered * 100).toFixed(2)} %)`);

  const red = new Set(inWindow.filter((s) => !s.up || s.notGreen.length > 0).map((s) => s.at.slice(0, 16)));
  const greenRatio = (minutes.size - red.size) / elapsed;
  const loops = inWindow.filter((s) => s.crashLoop).length;
  add('S2-services', greenRatio >= R.greenRatio && loops === 0, `${red.size} red and ${elapsed - minutes.size} unsampled of ${elapsed} minutes (green ${(greenRatio * 100).toFixed(3)} %), ${loops} crash-loop minutes`);

  const history = extras.history;
  const unreadable = 'the monitor history is unreadable: it cannot be ruled out';
  // the P1s as the monitor opened them: the device-lost grace of spec §10.5 (a ladder power cycle or reboot,
  // recovery.activeRung, at most 180 s) is applied by the monitor before an incident exists, so nothing is excluded here
  // and nothing is derived from the phone's samples
  const p1 = [...new Set([...inWindow.flatMap((s) => s.p1), ...(history?.p1 ?? [])])].sort();
  add('S3-no-p1', history !== null && p1.length === 0, history === null ? `${unreadable} that a P1 opened` : p1.length === 0 ? 'no P1 incident' : `P1 incidents: ${p1.join(' ')}`);

  // a run is proof or failure only when it ended PASSED or FAILED (DEFERRED, ABORTED: neither); the history adds the runs
  // that started and ended between two samples
  const FINAL = new Set(['PASSED', 'FAILED']);
  const runs = new Map<string, { slot: string; state: string; failureClass: string | null; startedAt: string; trigger: string | null }>();
  for (const s of inWindow) for (const p of s.probes) {
    if (p.runId !== null && p.startedAt !== null && p.runState !== null && FINAL.has(p.runState) && Date.parse(p.startedAt) >= start) {
      runs.set(p.runId, { slot: p.slot, state: p.runState, failureClass: p.failureClass, startedAt: p.startedAt, trigger: p.trigger });
    }
  }
  for (const r of history?.runs ?? []) {
    if (FINAL.has(r.state) && Date.parse(r.startedAt) >= start && Date.parse(r.startedAt) < end) runs.set(r.id, { slot: r.slot, state: r.state, failureClass: r.failureClass, startedAt: r.startedAt, trigger: r.trigger });
  }
  const finished = [...runs.values()].filter((r) => r.trigger === 'SCHEDULE' || r.trigger === 'RETRY');
  const passed = finished.filter((r) => r.state === 'PASSED').length;
  let doubleSystem = 0;
  for (const slot of new Set(finished.map((r) => r.slot))) {
    const seq = finished.filter((r) => r.slot === slot).sort((a, b) => a.startedAt.localeCompare(b.startedAt));
    for (let i = 1; i < seq.length; i += 1) if (seq[i]?.failureClass === 'SYSTEM_SIDE' && seq[i - 1]?.failureClass === 'SYSTEM_SIDE') doubleSystem += 1;
  }
  const stale = inWindow.filter((s) => s.probes.some((p) => p.pausedReason === null && p.ageMs !== null && p.ageMs > p.p2AfterMs)).length;
  const probeOk = history !== null && finished.length > 0 && passed / finished.length >= R.probePassRatio && doubleSystem === 0 && stale === 0;
  add('S4-probes', probeOk, `${history === null ? `${unreadable} that a probe run failed; ` : ''}${passed}/${finished.length} scheduled probe runs passed, ${doubleSystem} back-to-back system-side failures, ${stale} minutes with evidence older than its P2 bound`);

  const b5 = inWindow.filter((s) => s.b5Down.length > 0).length;
  add('S5-b5', b5 === 0, `${b5} minutes with a B5 check down`);

  // every increase between two answered minutes is a new dead letter (the index forgets records after 72 h, so the last
  // count minus the first could hide one)
  const ups = inWindow.filter((s) => s.up);
  let dlqGrowth = 0;
  for (let i = 1; i < ups.length; i += 1) dlqGrowth += Math.max(0, (ups[i]?.dlq ?? 0) - (ups[i - 1]?.dlq ?? 0));
  add('S6-dead-letters', dlqGrowth === 0, `${dlqGrowth} new unredriven dead letters`);

  const disks = ups.filter((s) => s.diskPct !== null);
  const first = disks[0];
  const last = disks[disks.length - 1];
  let diskOk = first !== undefined && last !== undefined;
  let diskDetail = 'no disk reading';
  if (first !== undefined && last !== undefined) {
    const days = (Date.parse(last.at) - Date.parse(first.at)) / DAY;
    const rate = days > 0 ? ((last.diskPct ?? 0) - (first.diskPct ?? 0)) / days : 0;
    const left = rate > 0 ? (R.diskLimitPct - (last.diskPct ?? 0)) / rate : Infinity;
    diskOk = (last.diskPct ?? 100) < R.diskLimitPct && left >= R.diskDays;
    diskDetail = `disk ${String(first.diskPct)} % → ${String(last.diskPct)} %; ${left === Infinity ? 'not growing' : `${left.toFixed(0)} days to ${R.diskLimitPct} %`}`;
  }
  add('S7-disk', diskOk, diskDetail);

  const phoneSamples = inWindow.filter((s) => s.phone !== null);
  // the phone's audit is the authority when it could be read (every attempt, C14-3); otherwise the samples' lastRung
  const reboots = extras.reboots === null
    ? rebootStarts(inWindow)
    : [...new Set(extras.reboots.map((iso) => Math.round(Date.parse(iso) / MIN) * MIN))].filter((t) => t >= start && t < end).sort((a, b) => a - b);
  const worstDay = maxInWindow(reboots, DAY);
  const unauthorized = phoneSamples.filter((s) => s.phone?.deviceState === 'unauthorized').length;
  const human = phoneSamples.filter((s) => s.phone?.recovery === 'human').length;
  add('S8-phone', unauthorized === 0 && human === 0 && worstDay <= R.rebootsPerDay,
    phoneSamples.length === 0 ? 'no phone device on the board' : `${unauthorized} unauthorized minutes, ${human} minutes waiting for a human, at most ${worstDay} reboots in a day`);

  const acts = Object.entries(extras.interventions).filter(([, n]) => n > 0);
  const updated = extras.releaseTagNow !== state.releaseTag;
  add('S9-no-intervention', acts.length === 0 && !updated,
    `${acts.length === 0 ? 'no operator intervention' : acts.map(([k, n]) => `${k} ${n}`).join(', ')}${updated ? `; the release changed ${String(state.releaseTag)} → ${String(extras.releaseTagNow)}` : ''}`);

  const incomplete = !(c[0]?.ok ?? false);
  const failed = c.slice(1).some((x) => !x.ok);
  const verdict = failed ? 'FAIL' : incomplete ? 'INCOMPLETE' : 'PASS';

  const all = samples.filter((s) => Date.parse(s.at) >= start && Date.parse(s.at) < tailEnd);
  const anyPhone = all.some((s) => s.phone !== null);
  const tailBad = all.some((s) => s.phone?.deviceState === 'unauthorized');
  const tailCovered = new Set(all.map((s) => s.at.slice(0, 16))).size >= R.coverage * (state.hours + state.tailHours) * 60;
  const adbTail = !anyPhone ? 'NO_PHONE' : tailBad ? 'FAIL' : Date.parse(nowIso) >= tailEnd && tailCovered ? 'PASS' : 'PENDING';
  return { verdict, criteria: c, adbTail, endsAt: new Date(end).toISOString(), tailEndsAt: new Date(tailEnd).toISOString() };
}

/** When each REBOOT_DEVICE rung started (sample time minus the rung's age), one per minute at most. */
function rebootStarts(samples: readonly SoakSample[]): number[] {
  const starts = new Set<number>();
  for (const s of samples) {
    const p = s.phone;
    if (p?.lastRung === 'REBOOT_DEVICE' && p.lastRungAgeMs !== null && p.lastRungAgeMs < 2 * MIN) starts.add(Math.round((Date.parse(s.at) - p.lastRungAgeMs) / MIN));
  }
  return [...starts].map((m) => m * MIN).sort((a, b) => a - b);
}
function maxInWindow(times: readonly number[], windowMs: number): number {
  let best = 0;
  for (let i = 0, j = 0; j < times.length; j += 1) {
    while ((times[j] ?? 0) - (times[i] ?? 0) >= windowMs) i += 1;
    best = Math.max(best, j - i + 1);
  }
  return best;
}

export function renderSoakReport(state: SoakState, v: SoakVerdict): string {
  const lines = [
    `# Soak ${state.id}: ${v.verdict}`, '',
    `Started ${state.startedAt}, ${state.hours} h (ends ${v.endsAt}); release ${String(state.releaseTag)}. adb tail to ${v.tailEndsAt}: ${v.adbTail}.`, '',
    '| Criterion | Result | Detail |', '|---|---|---|',
    ...v.criteria.map((c) => `| ${c.id} | ${c.ok ? 'ok' : 'NOT MET'} | ${c.detail} |`),
  ];
  return `${lines.join('\n')}\n`;
}

/** Operator actions that keep the system running (spec B7 "elle müdahale"), per database: changing a mailbox, the AI
 *  mode or the global stop, touching the phone by hand, re-driving a dead letter, setting a maintenance window or an
 *  alert channel. Ordinary use (answering a customer, closing a conversation, logging in) is not an intervention. A
 *  recovery rung the operator asked for is audited by the phone as `RECOVERY_RUN` with `detail.requestedBy = 'gateway'`
 *  (its actor is the phone's own, C14-3), so it is matched by that detail. */
export const INTERVENTION_ACTIONS: Readonly<Record<string, readonly string[]>> = {
  v2_mail: ['MAILBOX_UPDATED', 'MAILBOX_PAUSED', 'MAILBOX_RESUMED', 'WATCHER_RESTARTED', 'INBOUND_ITEM_RETRIED', 'DLQ_REDRIVEN'],
  v2_conversation: ['AI_MODE_CHANGED', 'SENDS_HALTED', 'SENDS_RESUMED', 'ACCOUNT_AI_ENABLED', 'ACCOUNT_AI_DISABLED'],
  v2_phone: ['MANUAL_INPUT', 'MODE_CHANGED', 'HALT_SET', 'HALT_LIFTED', 'VERSION_VALIDATED', 'DLQ_REDRIVEN'],
  v2_monitor: ['MAINTENANCE_SET', 'DLQ_REDRIVEN', 'RECOVERY_REQUESTED', 'ALERT_CHANNEL_SET', 'PROBE_MAILBOX_SET'],
};

/** `<action>|<count>` lines of the operator's intervention actions in one database over the soak window. */
export function interventionSql(database: string, tenantId: string, sinceIso: string, untilIso: string): string {
  const actions = INTERVENTION_ACTIONS[database];
  if (actions === undefined || !/^[0-9a-f-]{36}$/.test(tenantId) || Number.isNaN(Date.parse(sinceIso)) || Number.isNaN(Date.parse(untilIso))) throw new Error('interventionSql: bad input');
  const byOperator = `("actorKind" = 'operator' AND "action" IN (${actions.map((a) => `'${a}'`).join(', ')}))`;
  const asked = database === 'v2_phone' ? ` OR ("action" = 'RECOVERY_RUN' AND "detail"->>'requestedBy' = 'gateway')` : '';
  // `jeeta stop-all` on the machine halts the sends as the breakglass user (spec §6.3, actor { system, breakglass })
  const breakglass = database === 'v2_conversation' ? ` OR ("action" = 'SENDS_HALTED' AND "actorKind" = 'system' AND "actorId" = 'breakglass')` : '';
  return `SELECT "action" || '|' || count(*) FROM "audit_log" WHERE "tenantId" = '${tenantId}' AND "at" >= '${new Date(sinceIso).toISOString()}' AND "at" < '${new Date(untilIso).toISOString()}' AND (${byOperator}${asked}${breakglass}) GROUP BY "action" ORDER BY 1`;
}

const TS = (col: string): string => `to_char(${col} AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"')`;
/** The tenant-and-window filter of the two queries below; the instants are re-printed by Date, never pasted. */
function windowFilter(tenantId: string, sinceIso: string, untilIso: string): (col: string) => string {
  if (!/^[0-9a-f-]{36}$/.test(tenantId) || Number.isNaN(Date.parse(sinceIso)) || Number.isNaN(Date.parse(untilIso))) throw new Error('soak query: bad input');
  const since = new Date(sinceIso).toISOString();
  const until = new Date(untilIso).toISOString();
  return (col) => `"tenantId" = '${tenantId}' AND ${col} >= '${since}' AND ${col} < '${until}'`;
}

/** One JSON document from v2_monitor (contracts §6.6(b) `incidents`, `probe_runs`; ids, codes and times only): the P1
 *  incidents opened in the window and the scheduled or retry probe runs started in it that ended PASSED or FAILED.
 *  Proven on PostgreSQL 16 against those columns while this plan was reviewed. */
export function soakHistorySql(tenantId: string, sinceIso: string, untilIso: string): string {
  const w = windowFilter(tenantId, sinceIso, untilIso);
  return `SELECT json_build_object(
  'p1', coalesce((SELECT json_agg("id" ORDER BY "openedAt") FROM "incidents" WHERE ${w('"openedAt"')} AND "severity" = 'P1'), '[]'::json),
  'runs', coalesce((SELECT json_agg(json_build_object('id', "id", 'slot', "kind" || '-' || "depth", 'trigger', "trigger", 'state', "state", 'failureClass', "failureClass", 'startedAt', ${TS('"startedAt"')}) ORDER BY "startedAt") FROM "probe_runs" WHERE ${w('"startedAt"')} AND "trigger" IN ('SCHEDULE', 'RETRY') AND "state" IN ('PASSED', 'FAILED')), '[]'::json)
)`;
}

/** One ISO instant per line: every REBOOT_DEVICE attempt the phone audited in the window (RECOVERY_RUN, C14-3). */
export function rebootsSql(tenantId: string, sinceIso: string, untilIso: string): string {
  const w = windowFilter(tenantId, sinceIso, untilIso);
  return `SELECT ${TS('"at"')} FROM "audit_log" WHERE ${w('"at"')} AND "action" = 'RECOVERY_RUN' AND "detail"->>'rung' = 'REBOOT_DEVICE' ORDER BY 1`;
}

/** `soak-<YYYYMMDD-HHMM>` id and the minute key of a sample file. */
export const soakId = (iso: string): string => `${iso.slice(0, 10).replace(/-/g, '')}-${iso.slice(11, 16).replace(':', '')}`;
export const minuteOf = (iso: string): string => `${iso.slice(0, 16)}:00.000Z`;
export const sampleFile = (minuteIso: string): string => `${minuteIso.slice(0, 16).replace(/[-:]/g, '')}.json`;
```

`v2/deploy/ops/src/application/soak.use-case.ts`:

```ts
// v2/deploy/ops/src/application/soak.use-case.ts — `jeeta-ops soak start|sample|status|report` (spec B7, §15.2;
// C14-9). The state is /var/lib/jeeta/soak/current.json; one sample a minute (jeeta-soak-sample.timer) under
// /var/lib/jeeta/soak/<id>/samples/; the report reads them all plus the operator's interventions from the audit logs.
import { err, ok, type Clock } from '@jeeta/kernel';
import { DEFAULT_TENANT_ID } from '@jeeta/contracts';
import {
  INTERVENTION_ACTIONS, interventionSql, judgeSoak, minuteOf, rebootsSql, renderSoakReport, sampleFile, sampleOf, soakHistorySql, soakId,
  SoakHistorySchema, SoakSampleSchema, SoakStateSchema, type SoakHistory, type SoakSample, type SoakState, type SoakVerdict,
} from '../domain/soak';
import { opsError, type ClusterDb, type FileSystem, type Logger, type MonitorClient, type OpsResult, type ReleaseStore } from './ports';

export interface SoakDeps { files: FileSystem; monitor: MonitorClient; db: ClusterDb; releases: ReleaseStore; clock: Clock; logger: Logger; dir: string }
const ROOT = { mode: 0o700, uid: 0, gid: 0 } as const;

export class SoakUseCase {
  constructor(private readonly d: SoakDeps) {}

  private get statePath(): string { return `${this.d.dir}/current.json`; }

  async current(): Promise<SoakState | null> {
    const text = await this.d.files.readText(this.statePath);
    if (text === null) return null;
    try { return SoakStateSchema.parse(JSON.parse(text)); } catch { return null; }
  }

  async start(o: { hours: number; tailHours: number }): Promise<OpsResult<SoakState>> {
    const { d } = this;
    const now = d.clock.wallNowIso();
    const running = await this.current();
    if (running !== null && Date.parse(now) < Date.parse(running.startedAt) + (running.hours + running.tailHours) * 3_600_000) {
      return err(opsError('SOAK_RUNNING', `soak ${running.id} is still running (jeeta-ops soak status)`));
    }
    if (!Number.isInteger(o.hours) || o.hours < 1 || !Number.isInteger(o.tailHours) || o.tailHours < 0) return err(opsError('BAD_ARGUMENT', '--hours ≥ 1 and --tail-hours ≥ 0, whole hours'));
    const state: SoakState = { v: 1, id: soakId(now), startedAt: now, hours: o.hours, tailHours: o.tailHours, releaseTag: (await d.releases.readState()).current?.tag ?? null };
    await d.files.ensureDir(d.dir, ROOT);
    await d.files.ensureDir(`${d.dir}/${state.id}`, ROOT);
    await d.files.ensureDir(`${d.dir}/${state.id}/samples`, ROOT);
    await d.files.writeAtomic(this.statePath, `${JSON.stringify(state)}\n`, { mode: 0o600, uid: 0, gid: 0 });
    d.logger.info('soak started', { id: state.id, hours: state.hours, tailHours: state.tailHours });
    return ok(state);
  }

  /** Run every minute by the timer: a no-op without a running soak. */
  async sample(): Promise<'NO_SOAK' | 'ENDED' | 'SAMPLED'> {
    const { d } = this;
    const state = await this.current();
    if (state === null) return 'NO_SOAK';
    const now = d.clock.wallNowIso();
    if (Date.parse(now) >= Date.parse(state.startedAt) + (state.hours + state.tailHours) * 3_600_000) return 'ENDED';
    const snap = await d.monitor.snapshot();
    const minute = minuteOf(now);
    const s = sampleOf(snap.ok ? snap.value : null, minute);
    await d.files.writeAtomic(`${d.dir}/${state.id}/samples/${sampleFile(minute)}`, `${JSON.stringify(s)}\n`, { mode: 0o600, uid: 0, gid: 0 });
    return 'SAMPLED';
  }

  async report(): Promise<OpsResult<{ state: SoakState; verdict: SoakVerdict; text: string }>> {
    const { d } = this;
    const state = await this.current();
    if (state === null) return err(opsError('NO_SOAK', 'no soak has been started (jeeta-ops soak start)'));
    const dir = `${d.dir}/${state.id}/samples`;
    const samples: SoakSample[] = [];
    for (const name of (await d.files.list(dir)).sort()) {
      const text = await d.files.readText(`${dir}/${name}`);
      let json: unknown = null;
      try { json = text === null ? null : JSON.parse(text); } catch { json = null; }
      const parsed = SoakSampleSchema.safeParse(json);
      if (parsed.success) samples.push(parsed.data);                  // an unreadable sample is a missing minute
    }
    const now = d.clock.wallNowIso();
    const until = new Date(Math.min(Date.parse(now), Date.parse(state.startedAt) + state.hours * 3_600_000)).toISOString();
    const interventions: Record<string, number> = {};
    const dbs = await d.db.databases();
    for (const database of Object.keys(INTERVENTION_ACTIONS)) {
      if (dbs.ok && !dbs.value.includes(database)) continue;           // the phone database exists only with the phone stack
      const r = await d.db.select(database, interventionSql(database, DEFAULT_TENANT_ID, state.startedAt, until));
      if (!r.ok) { interventions[`${database}:QUERY_FAILED`] = 1; continue; }
      for (const line of r.value.split('\n').filter((l) => l !== '')) {
        const [action, count] = line.split('|');
        interventions[`${database}:${action ?? '?'}`] = Number(count);
      }
    }
    // what happened between two samples: the monitor's P1 incidents and finished probe runs (unreadable → null → S3/S4 fail)
    const raw = await d.db.select('v2_monitor', soakHistorySql(DEFAULT_TENANT_ID, state.startedAt, until));
    let history: SoakHistory | null = null;
    if (raw.ok) {
      try {
        const parsed = SoakHistorySchema.safeParse(JSON.parse(raw.value));
        history = parsed.success ? parsed.data : null;
      } catch {
        history = null;
      }
    }
    // every REBOOT_DEVICE attempt the phone audited (only with the phone stack; unreadable → the samples decide)
    let reboots: string[] | null = null;
    if (dbs.ok && dbs.value.includes('v2_phone')) {
      const r = await d.db.select('v2_phone', rebootsSql(DEFAULT_TENANT_ID, state.startedAt, until));
      if (r.ok) reboots = r.value.split('\n').filter((l) => l !== '');
    }
    const verdict = judgeSoak(state, samples, { interventions, releaseTagNow: (await d.releases.readState()).current?.tag ?? null, history, reboots }, now);
    return ok({ state, verdict, text: renderSoakReport(state, verdict) });
  }
}
```

`v2/docs/runbooks/soak-test.md`:

````markdown
# Runbook: the 72-hour soak test (dayanıklılık testi)

Spec §3 B7 ("72 saatlik bir dayanıklılık testi elle müdahale olmadan geçer"), §15.2 (adb authorisation survives 8 days),
§12.8; plan 14 C14-9. Owner: the operator. Run it once before go-live, after every release that changes a service's
start, its supervision or the phone stack, and once a quarter.

## 1. Before you start

- Every ring green; no open incident; `sudo jeeta-ops status` without `pending`; every host job ok.
- The probes you want covered are configured and passing (e-mail; WhatsApp and Instagram when their channels are in
  use): the board's probe rows show a recent success.
- No release is planned for the next 3 days (an update during the soak fails it).
- Decide what normal use continues: customers may write and you may answer them — that is the point. What you must
  not do is keep the system running by hand (§3).

## 2. Start

```bash
sudo jeeta-ops soak start                 # 72 h, then the adb tail to 192 h (8 days)
sudo jeeta-ops soak status                # any time: the criteria so far
```

`jeeta-soak-sample.timer` writes one sample of the monitor's snapshot every minute under `/var/lib/jeeta/soak/`.

## 3. During the soak — do not intervene

Each of these fails the soak (`S9-no-intervention`), because B7 says "without manual intervention": pausing or
resuming a mailbox or the phone, changing the AI mode or stopping sends, typing on the phone through manual input,
lifting a halt, validating an app version, running a recovery rung by hand, re-driving a dead letter, setting a
maintenance window, changing an alert channel, running `update.sh`. Logging in, reading the board, answering customers,
acknowledging an alarm are normal use. If something needs you, act — a real customer comes first — and start a new
soak afterwards.

## 4. The verdict (after 72 hours)

```bash
sudo jeeta-ops soak report                # exit 0 PASS, 1 FAIL, 3 INCOMPLETE
```

| Criterion | Pass |
|---|---|
| `S1-coverage` | 72 h elapsed and at least 99 % of the minutes sampled |
| `S2-services` | every service green in at least 99.9 % of the minutes (a minute without a sample or with the monitor unreachable is red); no crash-loop minute |
| `S3-no-p1` | no P1 incident — also none that opened and resolved between two samples (the report reads the monitor's incidents; if it cannot, the criterion is not met). A power cycle or reboot the ladder ran is not one: the monitor holds `monitor.device-lost` back for at most 180 s while the ring shows `recovery.activeRung` (spec §10.5); a phone still away after that pages, and that P1 counts |
| `S4-probes` | at least 99 % of the scheduled and retry probe runs that ended passed or failed did pass (read from the monitor's probe runs, so a failure retried within a minute counts; a deferred or aborted run counts neither way); never two system-side failures in a row; no probe evidence older than its P2 bound while not paused |
| `S5-b5` | `monitor.b5-unexplained` and `monitor.b5-overdue` never down |
| `S6-dead-letters` | no new unredriven dead letter (every increase between two minutes counts) |
| `S7-disk` | the disk would not reach 80 % within 30 days at the soak's rate |
| `S8-phone` | the phone never `unauthorized`, never waiting for a human, at most 3 reboot attempts in any 24 h (from the phone's audit) |
| `S9-no-intervention` | none of §3's actions; the release unchanged |

Then run the alert review over the same window (`alert-tuning.md` §1) and record both:
`docs/v2/drills/<YYYY-MM-DD>-soak.md` — the report verbatim, the alert-review table, and one line per `NOT MET`
criterion with its cause. A FAIL is fixed and the soak repeated; it is not argued away.

## 5. The adb tail (8 days)

Sampling continues to 192 h. On day 8 run `sudo jeeta-ops soak report` again: the header line's `adb tail to <time>: PASS.`
proves spec §15.2 ("8 günden sonra da durur"); `FAIL` means the phone became unauthorized — run
`sudo -u jeeta-phone jeeta-phone doctor` (item `adb-auth-persistent`) and see `phone-recovery.md` §4. Add the line to the
same evidence file.
````

- [ ] **Step 4: Run them and see them pass**

Run from `v2/`: `pnpm --filter @jeeta/ops exec jest --config jest.config.cjs src/domain/soak.spec.ts src/application/soak.use-case.spec.ts && pnpm typecheck && pnpm lint`
Expected: `Tests: 17 passed, 17 total` (14 in `soak.spec.ts`, 3 in `soak.use-case.spec.ts`); `pnpm typecheck` and `pnpm lint` exit 0.

- [ ] **Step 5: Commit**

```bash
cd .. && git add v2/deploy/ops/src/domain/soak.ts v2/deploy/ops/src/domain/soak.spec.ts v2/deploy/ops/src/application/soak.use-case.ts \
  v2/deploy/ops/src/application/soak.use-case.spec.ts v2/docs/runbooks/soak-test.md \
  && git commit -m "feat(v2-ops): sample the soak every minute and judge it only on evidence" && cd v2
```
