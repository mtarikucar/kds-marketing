# Jeeta v2 Operations Baseline (10) Implementation Plan (part 2 of 2)

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Make the one always-on machine installable, releasable, updatable and recoverable without guesswork: a machine set-up runbook, the secrets layout with an age-encrypted offline package, a release job that builds every v2 image and signs it keyless on `jeeta2-*` tags, an operator-run `update.sh` that verifies every signature before anything changes and rolls back with `down.sql`, hourly and daily backups shipped off-site with restic, a monthly automatic restore drill, a disk budget, and a security review of the internet-facing path — each piece reporting to the monitor through its host-job status file.

**Architecture:** One host tool, the private workspace package `@jeeta/ops` (`v2/deploy/ops`, CLI `jeeta-ops`), hexagonal like a service: pure rules in `src/domain` (release tags and the manifest, the resolved compose configuration, env drift, the secret files, backup and disk rules, update decisions, the audit evaluators), use cases in `src/application` behind ports (`ImageVerifier`, `ComposeStack`, `ClusterDb`, `Restic`, `DrillSandbox`, `MonitorClient`, …), adapters at the edge that call `docker`, `cosign` (pinned image), `restic` (pinned image), `tar`/`age` and `systemctl` with argument arrays only, and one composition root. A signed **deploy bundle** image (`jeeta-v2-deploy`, FROM scratch) carries `release.json` with every image digest, the compose file, env templates, host units and the host tools themselves, so the machine trusts nothing it has not verified; `update.sh` and systemd timers on the host run `jeeta-ops`.

**Tech Stack:** Node 24.21.0 (host tarball SHA-256 pinned), pnpm 12.8.1, TypeScript 6.0.3 (`strict`, `noUncheckedIndexedAccess`, `module: node20`, CommonJS), zod 4.6.5, Jest 30.5.2 + @swc/jest 0.2.39, ESLint 10.11.0 + typescript-eslint 8.71.0; Docker Engine 29.4.3 + Compose plugin 5.1.3 + buildx 0.34.0 (Ubuntu 24.04 packages); images by digest: `postgres:16.15-alpine@sha256:721873c34ceb9f8d8fc265984940dc982404c105f19ad51be9fdc5970a6080ea`, `node:24.21.0-bookworm-slim@sha256:0e0ff40c39bc087845bfb27465a0df4ea419520094bc35842ff83dd8cbe6f9b6`, **new pins** `restic/restic:0.19.1@sha256:136600b6ff6843d61d355f7f71f460a166429f35de6fd11b568fece3c9a4d510`, `ghcr.io/sigstore/cosign/cosign:v3.1.3@sha256:9e5c2f2edc34351160407ca3416c61855bdf9403c3c5936e0f0be7fc261611b8`, `registry:3.1.2@sha256:ddf754342cfc8acc51a56d5d0ab6af06826461864460636d8bd5c546dab2a7b8` (tests only); age 1.1.1 (Ubuntu package `age`); GitHub Actions `sigstore/cosign-installer@v4.1.2` with cosign v3.1.3.

**Spec:** `docs/superpowers/specs/2026-10-02-jeeta-v2-architecture-design.md` (sections §12 all; §10.1, §10.2, §10.4 "Silme günlüğü yedekten bağımsızdır", §10.5; §9.7; §11.2 "Genişlet / daralt", rollback; §13.3 tag trap; T14, T17, T18, T19; B8) and
`docs/v2/contracts.md` (§0 D61, D225, D231, D232, D233; §1.4; §5.1; §6.x (a) env tables; §6.5(i); §6.6(g); §9 all; §11 Toolchain)

**Depends on:** `2026-10-02-jeeta-v2-01a-foundation-workspace-libs.md`, `2026-10-02-jeeta-v2-01b-foundation-bus-persistence-infra.md` (with `-part-2.md`, `-part-3.md`: `deploy/compose/compose.yaml`, `deploy/postgres/{init,teardown}/010-<svc>.sql`, the `nats-provision` image with `dist/keygen.js` and `dist/render-config.js`, the migrate images' `jeeta-migrate-down`), `2026-10-02-jeeta-v2-01c-foundation-arch-testkit-ci.md` (`.github/workflows/v2-ci.yml`, `./.github/actions/v2-setup`, the no-skip reporter, `assertEnvParity`), `2026-10-02-jeeta-v2-02-auth-service.md`, `2026-10-02-jeeta-v2-03-monitor-service.md` (with parts 2, 3: `GET /snapshot`, `monitor.host-job:<job>`), `2026-10-02-jeeta-v2-04-gateway-console.md` (gateway image, `cloudflared`, job `console`), `2026-10-02-jeeta-v2-05-phone-liveness-device-experiments.md` (with part 2: `/opt/jeeta-phone` layout, `/usr/local/bin/jeeta-phone migrate up|down --steps N`, `JEETA_PHONE_RELEASE_DIR`, job `emulator` of `v2-ci.yml`), `2026-10-02-jeeta-v2-06-mail-service.md` (with parts 2, 3), `2026-10-02-jeeta-v2-07-conversation-service.md` (`restore-hold` CLI, `CONV_ERASURE_LOG_FILE`, package `@jeeta/jeeta-cli` = `jeeta stop-all`), `2026-10-02-jeeta-v2-08-agent-service.md`, `2026-10-02-jeeta-v2-09-email-end-to-end.md` (M2 compose smoke; this plan adds nothing to it). Every one of them is merged to `main` before this branch is cut.

This plan is split in two files (PLAN-RULES 18), executed in order on the same branch: **part 1** (this file) holds the global sections, the Contract additions, the file map and Tasks 1–12 (the package, its domain rules and its use cases with in-memory fakes); **part 2** (`2026-10-02-jeeta-v2-10-operations-baseline-part-2.md`) Tasks 13–23 (adapters, contract tests against real Docker, PostgreSQL, restic, cosign and a registry, the CLI, the images, the host install, the CI release job, the end-to-end chain, the runbooks and the verification).

## Global Constraints

- Branch `feat/v2-10-operations-baseline`, cut from `main` after plans 01a–09 are merged; never commit on `main`. Plain conventional commits with scope `v2-ops`, `v2-deploy`, `v2-ci` or `v2-docs`, and **no** AI/Claude trailer, footer, co-author line or marker anywhere (commit, branch, PR title or body).
- v1 is read-only (spec §5.2, B8): nothing under `backend/`, `frontend/`, `desktop/`, `docker-compose*.yml` or `.github/workflows/{ci,deploy,cutover,release-desktop}.yml` changes. The only file outside `v2/` this plan touches is `.github/workflows/v2-ci.yml` (plan 01c's).
- Every command runs from `v2/` unless the step names another directory; commits run from the repository root (`cd ..` first, `cd v2` after). Behind a TLS-inspecting proxy only: `export NODE_EXTRA_CA_CERTS=/etc/ssl/certs/ca-certificates.crt` and `docker build --secret id=extra_ca,src=$NODE_EXTRA_CA_CERTS …` (contracts §11 e.1).
- Versions only through the catalog (`catalog:` / `workspace:*`), never `latest`, never a caret (D48); this plan adds no npm package. Third-party images only by digest (the pins above); the host's Node tarball is checked against the pinned SHA-256 `fd8e59d5a511510f6a298afb548f18c7d2b1be404d8b4a27d94fbe49f56cb2d6` (`node-v24.21.0-linux-x64.tar.xz`, nodejs.org `SHASUMS256.txt`, read 2026-10-03).
- Release tags are `jeeta2-<major>.<minor>.<patch>[-<pre>]` and **never start with `v`**: v1's production deploy fires on `v*.*.*`, where `*` matches anything but `/` (spec §13.3).
- Images are pulled and run only by `@sha256:` digest; each digest is accepted only when cosign verifies a keyless signature whose certificate identity is exactly `https://github.com/<owner>/<repo>/.github/workflows/v2-ci.yml@refs/tags/<the tag being installed>` and whose issuer is `https://token.actions.githubusercontent.com` (spec §12.5, contracts §9.6, R3). No self-hosted CI runner ever runs on the machine (spec §12.5).
- `update.sh` runs only when the operator runs it (no timer): explicit tag → digests → every signature and signer verified → pull → one-shot migrations → ordered restarts → at most **180 s** for the monitor's green (restarted service's heartbeat `up` on a new instance and none of its K1 checks `down`; `unknown` does not block) → otherwise the `down.sql` of exactly the migrations it applied, then the previous images (spec §12.5, §11.2, D225). The work runs in the transient unit `jeeta-update.service`, so a dropped SSH session cannot stop it half-way; an update that a power loss or a killed process interrupted leaves a `pending` record in `state.json`, and the next run rolls it back first (`UPDATE_INTERRUPTED`).
- Backups (spec §12.6, T19): hourly cluster-consistent `pg_basebackup` (WAL included) + daily `pg_dump` per database, both to restic off-site with retention **hourly 48, daily 30, monthly 12**; the erasure-log file on its own path, never forgotten, shipped on every change (spec §10.4); a **monthly automatic restore drill** into an empty PostgreSQL on the same machine; NATS streams and evidence files are never backed up. Every host job writes `/var/lib/jeeta/jobs/<job>.json` at its start and end (contracts §9.4).
- Restore order (spec §12.6): (1) the whole cluster from one consistent physical snapshot; (2) `RESTORE_HOLD` **before any service starts**; (3) services start and close the gap; (4) the erasure log is re-applied; (5) the operator reviews "insan bekliyor" and enables the AI with step-up.
- Secrets (spec T18, §10.2, D40, D61): only on the machine, as files of mode **0400** owned by the one uid that reads them, never an environment value, never in the repository (not even encrypted), never printed or logged; one key ring per sealing/HMAC service; the secret package (`/etc/jeeta` + the adb key) is encrypted with **age** to a recipient whose private key the owner keeps off the machine; the restic password is typed in by the owner and kept off the machine too.
- Disk (spec §9.7): container logs `json-file` 5 × 20 MB; JetStream ≤ 5 GB; evidence 10 GB; staged backups deleted after the off-site copy; ≥ 80 % `P2`, ≥ 90 % `P1` (the monitor's); at **≥ 95 %** the backup writers refuse to start; journald capped at 1 GiB.
- Machine (spec §10.5, §12.4, T17): Ubuntu Server 24.04 LTS, LUKS with TPM auto-unlock, no inbound port (the console arrives through the Cloudflare tunnel), SSH only over Tailscale with keys, adb on localhost only, no container mounts the Docker socket, the evidence directory or the host loopback.
- Hexagonal (spec §6.1, PLAN-RULES 3) applied to the host tool: `deploy/ops/src/domain/**` and `src/application/**` import only their own layers, `@jeeta/kernel`, the `@jeeta/contracts` root entry and `zod` (the tool's own file formats); no `node:*`, no `process`, no `Date.now()` / `new Date()`, no timers; `node:child_process` only in `src/adapters/process.ts`; wiring only in `src/composition/`.
- Infrastructure missing → a test **fails, never skips** (spec §13.1): the Docker-backed suites of this plan run in the CI lane `ops` (`pnpm --filter @jeeta/ops test:ops`); every container they start carries `jeeta-v2-test=1` (or the suite's own unique label) and is removed by the suite.
- The repository is public (spec §10.6): test data is synthetic — addresses under `example.com`, phone numbers `+90 500 000 00 0X`, documentation IPs `192.0.2.x`, Tailscale-range samples `100.64.0.0/10`; no owner, registry, bucket name, token or key appears in a committed file (placeholders `<owner>`, `<repo>`, `<bucket>`).

## Review Focus

1. **Code or images that the v2 workflow did not sign for exactly this tag reach the machine** — an unsigned digest, a signature over another digest, a bundle whose `release.json` names another tag or registry, a `v…` tag: `deploy/ops/src/application/update.use-case.spec.ts` "one unsigned image", "a signature over another digest", "a bundle whose release.json names another tag", "refuses a tag that would fire v1's deploy" (Tasks 7, 8), `src/domain/release.spec.ts` (Task 1), and against a real registry and cosign `test/ops/ops-chain.ops.spec.ts` "refuses an unsigned bundle, and a signed bundle whose release.json names an unsigned image" (Task 21).
2. **A failed update leaves the machine half-migrated or on the new images** — a failed migration (and the failed row Prisma leaves behind), green not within 180 s, a changed `nats.conf`, a migration history edited by hand, an update that stopped half-way (power loss, a killed process, a dropped SSH session), the phone release of a first install: `update.use-case.spec.ts` "a failed migration reverts the ones already applied, newest service first", "not green within 180 s", "a changed nats.conf … restored on rollback", "a rehearsal", "an update that stopped half-way … is rolled back by the next run", "a rollback brings back the phone release that ran before" (Task 8), `update-rules.spec.ts` "refuses a history that lost a migration", "reverts --steps N only when…" (Task 5), `ops-state.spec.ts` "records an update in progress" (Task 1).
3. **A backup that cannot be restored, or a restore that answers customers** — the drill must restore every database from the newest off-site snapshot, read every table, put the AI on `RESTORE_HOLD` in a sandbox that cannot reach production; a real restore must hold the AI before any service starts and bring the erasure log back first: `drill-restore.use-case.spec.ts` (Task 11), `test/ops/pg-volumes.ops.spec.ts` (Task 16), `test/ops/ops-chain.ops.spec.ts` "bootstraps the databases from the verified bundle, backs up, ships off-site, and the drill restores and holds the AI" (Task 21).
4. **A secret or a port leaks** — a secret file readable by another uid or not 0400, a secret value in a compose `environment:`, a port published beyond `127.0.0.1`, a container with the Docker socket, the secret package readable without the owner's key, the restic credentials visible in `docker inspect`, the gateway answering without the Access assertion: `src/domain/secrets.spec.ts`, `compose.spec.ts`, `audit.spec.ts` (Tasks 2, 3, 6), `secrets-hostchecks.use-case.spec.ts` (Task 12), `test/ops/tar-age.ops.spec.ts` and `test/ops/restic.ops.spec.ts` (Tasks 15, 16).
5. **The disk fills silently** — a backup writer starting at ≥ 95 %, staging beyond its budget, uploaded files not deleted, unbounded container logs: `backup-rules.spec.ts`, `disk-budget.spec.ts` (Task 4), `backup.use-case.spec.ts` "physical refuses at 95 %", "offsite … deletes what it uploaded" (Task 10), `compose.spec.ts` "unbounded logs" (Task 2), `test/unit/host-install.spec.ts` "nothing schedules update.sh … and journald is capped at 1 GiB" (Task 19), audit A13 (Task 6).

## Contract additions and file map

Both are in part 1 (`2026-10-02-jeeta-v2-10-operations-baseline.md`): Contract additions R1–R12 and the file map. This
part continues on the same branch after Task 12.

---

### Task 13: The process runner and the host's files — releases, state, host-job status files

Spec §13.2 rule 5 kept for the host tool (one import site of `node:child_process`), §12.6 / contracts §9.4 (status
files written atomically, mode 0644, in `/var/lib/jeeta/jobs`), R5 (the releases, `current`, the state file 0600). The
runner never uses a shell: every program gets an argument array, and stdin/stdout can be files so a backup streams from
`docker exec` to disk without passing through memory. Every write is atomic (temporary file in the same directory,
fsync, mode and owner set, rename). These adapters touch only temporary directories in their tests, so they run in the
unit lane; `NodeFileSystem({ chown: false })` lets an unprivileged test keep the modes and skip the owners.

**Files:**
- Create: `v2/deploy/ops/src/adapters/process.ts`, `v2/deploy/ops/src/adapters/host-files.ts`, `v2/deploy/ops/test/unit/scripted-runner.ts`
- Test: `v2/deploy/ops/src/adapters/process.spec.ts`, `v2/deploy/ops/src/adapters/host-files.spec.ts`

**Interfaces:**
- Consumes: Tasks 1, 4, 7 — `EMPTY_STATE`, `OpsStateSchema`, `OpsState`, `ReleaseManifestSchema`, `ReleaseManifest`, `DiskUsage`, `FileFacts`, `hostJobFile`, `opsError`, the ports `FileSystem`, `HostJobStore`, `Random`, `ReleaseStore`; plan 01a — `HostJobStatusSchema`.
- Produces (`process.ts`): `interface RunResult { code; stdout; stderr }`, `interface RunOptions { input?; stdinFile?; stdoutFile?; env?; cwd?; timeoutMs? }`, `interface Cmd { file; args }`, `interface ProcessRunner { run(file, args, opts?); pipe(a, b, opts?) }`, `class NodeProcessRunner` (exit 124 on timeout, 127 when the program cannot start).
- Produces (`host-files.ts`): `class NodeFileSystem implements FileSystem { constructor(opts?: { chown?: boolean }) }`, `class NodeRandom implements Random`, `interface ReleasePaths { releases; current; state; envDir; phoneEnv }`, `class DiskReleaseStore implements ReleaseStore { constructor(files, paths, owner = { uid: 0, gid: 0 }) }`, `class DirHostJobStore implements HostJobStore { constructor(files, dir) }`.
- Produces (`test/unit/scripted-runner.ts`): `interface RecordedCall { file; args; opts }`, `type Answer`, `class ScriptedRunner implements ProcessRunner { calls; lines(file?) }`.

- [ ] **Step 1: Write the failing tests**

`v2/deploy/ops/test/unit/scripted-runner.ts`:

```ts
// A ProcessRunner double: records every call (program, argument array, options) and answers from a script.
import type { Cmd, ProcessRunner, RunOptions, RunResult } from '../../src/adapters/process';

export interface RecordedCall { file: string; args: string[]; opts: RunOptions }
export type Answer = (call: RecordedCall) => Partial<RunResult> | undefined;

export class ScriptedRunner implements ProcessRunner {
  readonly calls: RecordedCall[] = [];
  constructor(private readonly answer: Answer = () => undefined) {}

  run(file: string, args: readonly string[], opts: RunOptions = {}): Promise<RunResult> {
    const call = { file, args: [...args], opts };
    this.calls.push(call);
    return Promise.resolve({ code: 0, stdout: '', stderr: '', ...this.answer(call) });
  }

  async pipe(a: Cmd, b: Cmd, opts: Pick<RunOptions, 'stdoutFile' | 'env' | 'timeoutMs'> = {}): Promise<{ a: RunResult; b: RunResult }> {
    return { a: await this.run(a.file, a.args, opts), b: await this.run(b.file, b.args, opts) };
  }

  /** The argument arrays of every call to `file`, joined by spaces (arguments contain no spaces in these tests). */
  lines(file = 'docker'): string[] {
    return this.calls.filter((c) => c.file === file).map((c) => c.args.join(' '));
  }
}
```

`v2/deploy/ops/src/adapters/process.spec.ts`:

```ts
import { mkdtempSync, readFileSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { NodeProcessRunner } from './process';

const node = process.execPath;
const dir = mkdtempSync(path.join(tmpdir(), 'jeeta-ops-process-'));
afterAll(() => rmSync(dir, { recursive: true, force: true }));
const run = new NodeProcessRunner();

describe('NodeProcessRunner (argument arrays, never a shell)', () => {
  it('passes arguments byte for byte: shell metacharacters stay text', async () => {
    const r = await run.run(node, ['-e', 'process.stdout.write(process.argv[1])', "a;b $(c) 'd' & e"]);
    expect(r).toEqual({ code: 0, stdout: "a;b $(c) 'd' & e", stderr: '' });
  });
  it('feeds stdin from text or from a file, and streams stdout into a 0600 file', async () => {
    const echo = ['-e', 'process.stdin.pipe(process.stdout)'];
    expect((await run.run(node, echo, { input: 'from text' })).stdout).toBe('from text');
    writeFileSync(path.join(dir, 'in'), 'from a file');
    const out = path.join(dir, 'out');
    const r = await run.run(node, echo, { stdinFile: path.join(dir, 'in'), stdoutFile: out });
    expect(r).toEqual({ code: 0, stdout: '', stderr: '' });
    expect(readFileSync(out, 'utf8')).toBe('from a file');
    expect(statSync(out).mode & 0o777).toBe(0o600);
  });
  it('reports the exit code, 124 on a timeout and 127 when the program does not exist', async () => {
    expect((await run.run(node, ['-e', 'process.stderr.write("bad"); process.exit(3)'])).code).toBe(3);
    expect((await run.run(node, ['-e', 'setTimeout(() => undefined, 10000)'], { timeoutMs: 200 })).code).toBe(124);
    expect((await run.run(path.join(dir, 'no-such-program'), [])).code).toBe(127);
  });
  it('pipes one program into another', async () => {
    const r = await run.pipe({ file: node, args: ['-e', 'process.stdout.write("x".repeat(100000))'] }, { file: node, args: ['-e', 'let n=0;process.stdin.on("data",c=>n+=c.length).on("end",()=>process.stdout.write(String(n)))'] });
    expect([r.a.code, r.b.code, r.b.stdout]).toEqual([0, 0, '100000']);
  });
});
```

`v2/deploy/ops/src/adapters/host-files.spec.ts`:

```ts
import { mkdirSync, mkdtempSync, readFileSync, readlinkSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { DirHostJobStore, DiskReleaseStore, NodeFileSystem } from './host-files';
import { EMPTY_STATE } from '../domain/ops-state';
import { sampleManifest } from '../../test/unit/fixtures';

const root = mkdtempSync(path.join(tmpdir(), 'jeeta-ops-files-'));
afterAll(() => rmSync(root, { recursive: true, force: true }));
const files = new NodeFileSystem();
const me = { uid: -1, gid: -1 };
const p = (...parts: string[]): string => path.join(root, ...parts);

describe('NodeFileSystem', () => {
  it('writes atomically with the given mode, and reads back facts, lists and sizes', async () => {
    await files.ensureDir(p('a', 'b'), { mode: 0o700, ...me });
    await files.writeAtomic(p('a', 'b', 'f'), 'secret-shaped', { mode: 0o400, ...me });
    expect(readFileSync(p('a', 'b', 'f'), 'utf8')).toBe('secret-shaped');
    const facts = await files.facts(p('a', 'b', 'f'));
    expect([(facts?.mode ?? 0) & 0o777, (facts?.parentMode ?? 0) & 0o777]).toEqual([0o400, 0o700]);
    expect(await files.facts(p('missing'))).toBeNull();
    expect(await files.readText(p('missing'))).toBeNull();
    expect(await files.list(p('a', 'b'))).toEqual(['f']);
    expect(await files.list(p('missing'))).toEqual([]);
    expect(await files.sizeOf(p('a'))).toBe('secret-shaped'.length);
    expect(await files.uidOf('root')).toBe(0);
    expect(await files.uidOf('no-such-user-jeeta')).toBeNull();
  });
  it('measures the disk of the nearest existing parent', async () => {
    const usage = await files.diskUsage(p('not', 'yet', 'there'));
    expect(usage.usedPct).toBeGreaterThan(0);
    expect(usage.usedPct).toBeLessThanOrEqual(100);
    expect(usage.freeBytes).toBeGreaterThan(0);
  });
});

describe('DiskReleaseStore (R5) and DirHostJobStore (contracts §9.4)', () => {
  const store = new DiskReleaseStore(files, { releases: p('releases'), current: p('current'), state: p('ops', 'state.json'), envDir: p('etc-env'), phoneEnv: p('phone.env') }, me);
  it('reads a valid release.json, refuses a broken one, writes images.yaml', async () => {
    const tag = 'jeeta2-0.2.0';
    mkdirSync(p('releases', tag, 'deploy', 'env'), { recursive: true });
    writeFileSync(p('releases', tag, 'release.json'), JSON.stringify(sampleManifest({ tag })));
    expect(await store.exists(tag)).toBe(true);
    expect(await store.readManifest(tag)).toEqual({ ok: true, value: sampleManifest({ tag }) });
    writeFileSync(p('releases', tag, 'release.json'), '{"v":2}');
    expect(await store.readManifest(tag)).toMatchObject({ ok: false, error: { code: 'MANIFEST_INVALID' } });
    expect(await store.readManifest('jeeta2-9.9.9')).toMatchObject({ ok: false, error: { code: 'NO_MANIFEST' } });
    await store.writeImagesOverride(tag, 'services: {}\n');
    await store.writeComposeEnv(tag, 'JEETA_ETC=/etc/jeeta\n');
    expect(statSync(p('releases', tag, 'images.yaml')).mode & 0o777).toBe(0o644);
    expect(readFileSync(p('releases', tag, 'compose.env'), 'utf8')).toBe('JEETA_ETC=/etc/jeeta\n');
  });
  it('lists the env templates (not the template service), links the machine env files, activates atomically', async () => {
    const tag = 'jeeta2-0.3.0';
    mkdirSync(p('releases', tag, 'deploy', 'env'), { recursive: true });
    for (const n of ['mail', 'auth-migrate', 'hello', 'phone']) writeFileSync(p('releases', tag, 'deploy', 'env', `${n}.env.example`), `X_${n.length}=1\n`);
    expect((await store.envTemplates(tag)).map((t) => t.name)).toEqual(['auth-migrate', 'mail', 'phone']);
    await store.linkEnvFiles(tag);
    expect(readlinkSync(p('releases', tag, 'deploy', 'env', 'mail.env'))).toBe(p('etc-env', 'mail.env'));
    writeFileSync(p('phone.env'), 'A=1\n');
    expect(await store.machineEnv('phone')).toBe('A=1\n');
    await store.activate(tag);
    expect(readlinkSync(p('current'))).toBe(p('releases', tag));
    await store.activate('jeeta2-0.2.0');
    expect(readlinkSync(p('current'))).toBe(p('releases', 'jeeta2-0.2.0'));
    expect(await store.prune(['jeeta2-0.3.0'])).toBe(1);
    expect(await files.list(p('releases'))).toEqual(['jeeta2-0.3.0']);
  });
  it('keeps the state file 0600 and starts empty', async () => {
    expect(await store.readState()).toEqual(EMPTY_STATE);
    await store.writeState({ ...EMPTY_STATE, lastPruneAt: '2026-10-03T03:20:00.000Z' });
    expect((await store.readState()).lastPruneAt).toBe('2026-10-03T03:20:00.000Z');
    expect(statSync(p('ops', 'state.json')).mode & 0o777).toBe(0o600);
  });
  it('writes and reads host-job status files; an unparsable file reads as absent', async () => {
    mkdirSync(p('jobs'));
    const jobs = new DirHostJobStore(files, p('jobs'));
    const status = { v: 1 as const, job: 'backup-physical' as const, lastStartAt: '2026-10-03T04:05:00.000Z', lastFinishAt: null, lastOkAt: null, lastErrorCode: null, counts: {} };
    await jobs.write(status);
    expect(await jobs.read('backup-physical')).toEqual(status);
    expect(statSync(p('jobs', 'backup-physical.json')).mode & 0o777).toBe(0o644);
    writeFileSync(p('jobs', 'restore-drill.json'), 'not json');
    expect(await jobs.read('restore-drill')).toBeNull();
  });
});
```

- [ ] **Step 2: Run them and see them fail**

Run: `pnpm --filter @jeeta/ops exec jest --config jest.config.cjs src/adapters/process.spec.ts src/adapters/host-files.spec.ts`
Expected: FAIL — `Cannot find module '../../src/adapters/process' from 'test/unit/scripted-runner.ts'` / `Cannot find module './process'` and `Cannot find module './host-files'`.

- [ ] **Step 3: Implement**

`v2/deploy/ops/src/adapters/process.ts`:

```ts
// v2/deploy/ops/src/adapters/process.ts — the ONLY file of @jeeta/ops that imports node:child_process (spec §13.2 rule 5,
// kept for the host tool too; test/unit/layering.spec.ts pins it). Argument arrays only, never a shell; stdin and stdout
// can be files, so a backup streams from `docker exec` to disk without passing through memory.
import { spawn, type ChildProcess } from 'node:child_process';
import { createReadStream, createWriteStream } from 'node:fs';
import type { Readable, Writable } from 'node:stream';

export interface RunResult { code: number; stdout: string; stderr: string }
export interface RunOptions {
  /** Text written to the child's stdin, then closed. */
  input?: string;
  /** A file streamed to the child's stdin. */
  stdinFile?: string;
  /** The child's stdout streamed to this file (created 0600); `stdout` in the result is then empty. */
  stdoutFile?: string;
  /** Added to the parent's environment. */
  env?: Readonly<Record<string, string>>;
  cwd?: string;
  /** Kills the child (SIGKILL) after this many milliseconds; the result's code is then 124. */
  timeoutMs?: number;
}
export interface Cmd { file: string; args: readonly string[] }

/** Runs programs. The tests of every adapter script it (test/unit/scripted-runner.ts). */
export interface ProcessRunner {
  run(file: string, args: readonly string[], opts?: RunOptions): Promise<RunResult>;
  /** `a | b`: a's stdout into b's stdin; `stdoutFile` applies to b. */
  pipe(a: Cmd, b: Cmd, opts?: Pick<RunOptions, 'stdoutFile' | 'env' | 'timeoutMs'>): Promise<{ a: RunResult; b: RunResult }>;
}

const MAX_CAPTURE = 64 * 1024 * 1024;

function capture(stream: Readable | null): () => string {
  const chunks: Buffer[] = [];
  let size = 0;
  stream?.on('data', (c: Buffer) => {
    if (size < MAX_CAPTURE) { chunks.push(c); size += c.length; }
  });
  return () => Buffer.concat(chunks).toString('utf8');
}
/** Resolves with the exit code once the process AND its stdout file (if any) are closed; 127 when it cannot start. */
function exited(child: ChildProcess, file: Writable | null): Promise<number> {
  const proc = new Promise<number>((resolve) => {
    child.once('error', () => resolve(127));
    child.once('close', (code) => resolve(code ?? 1));
  });
  const flushed = file === null ? Promise.resolve() : new Promise<void>((resolve) => { file.once('close', () => resolve()); file.once('error', () => resolve()); });
  return Promise.all([proc, flushed]).then(([code]) => code);
}

export class NodeProcessRunner implements ProcessRunner {
  async run(file: string, args: readonly string[], opts: RunOptions = {}): Promise<RunResult> {
    const child = spawn(file, [...args], { cwd: opts.cwd, env: { ...process.env, ...opts.env }, stdio: ['pipe', 'pipe', 'pipe'] });
    const outFile = opts.stdoutFile === undefined ? null : createWriteStream(opts.stdoutFile, { mode: 0o600 });
    const stdout = outFile === null ? capture(child.stdout) : (child.stdout?.pipe(outFile), () => '');
    const stderr = capture(child.stderr);
    child.stdin?.on('error', () => undefined);
    if (opts.stdinFile !== undefined) createReadStream(opts.stdinFile).on('error', () => child.stdin?.end()).pipe(child.stdin);
    else child.stdin?.end(opts.input ?? '');
    let timedOut = false;
    const timer = opts.timeoutMs === undefined ? null : setTimeout(() => { timedOut = true; child.kill('SIGKILL'); }, opts.timeoutMs);
    const code = await exited(child, outFile);
    if (timer !== null) clearTimeout(timer);
    return { code: timedOut ? 124 : code, stdout: stdout(), stderr: stderr() };
  }

  async pipe(a: Cmd, b: Cmd, opts: Pick<RunOptions, 'stdoutFile' | 'env' | 'timeoutMs'> = {}): Promise<{ a: RunResult; b: RunResult }> {
    const env = { ...process.env, ...opts.env };
    const pa = spawn(a.file, [...a.args], { env, stdio: ['ignore', 'pipe', 'pipe'] });
    const pb = spawn(b.file, [...b.args], { env, stdio: ['pipe', 'pipe', 'pipe'] });
    pb.stdin?.on('error', () => undefined);
    pa.stdout?.pipe(pb.stdin);
    pa.once('error', () => pb.stdin?.end());
    const outFile = opts.stdoutFile === undefined ? null : createWriteStream(opts.stdoutFile, { mode: 0o600 });
    const bOut = outFile === null ? capture(pb.stdout) : (pb.stdout?.pipe(outFile), () => '');
    const aErr = capture(pa.stderr);
    const bErr = capture(pb.stderr);
    let timedOut = false;
    const timer = opts.timeoutMs === undefined ? null : setTimeout(() => { timedOut = true; pa.kill('SIGKILL'); pb.kill('SIGKILL'); }, opts.timeoutMs);
    const [codeA, codeB] = await Promise.all([exited(pa, null), exited(pb, outFile)]);
    if (timer !== null) clearTimeout(timer);
    return {
      a: { code: timedOut ? 124 : codeA, stdout: '', stderr: aErr() },
      b: { code: timedOut ? 124 : codeB, stdout: bOut(), stderr: bErr() },
    };
  }
}
```

`v2/deploy/ops/src/adapters/host-files.ts`:

```ts
// v2/deploy/ops/src/adapters/host-files.ts — the host file system (FileSystem, Random), /opt/jeeta/releases with the
// state file (ReleaseStore, R5) and the host job status files (HostJobStore, contracts §9.4). Writes are atomic: a
// temporary file in the same directory, fsync, owner and mode set, then rename.
import { randomBytes } from 'node:crypto';
import { chmod, chown, lstat, mkdir, open, readdir, readFile, rename, rm, stat, statfs, symlink } from 'node:fs/promises';
import { dirname, join } from 'node:path';
import { err, ok } from '@jeeta/kernel';
import { HostJobStatusSchema, type HostJobName, type HostJobStatus } from '@jeeta/contracts';
import { EMPTY_STATE, OpsStateSchema, type OpsState } from '../domain/ops-state';
import { ReleaseManifestSchema, type ReleaseManifest } from '../domain/release';
import type { DiskUsage } from '../domain/backup-rules';
import type { FileFacts } from '../domain/secrets';
import { hostJobFile } from '../domain/host-job';
import { opsError, type FileSystem, type HostJobStore, type OpsResult, type Random, type ReleaseStore } from '../application/ports';

const missing = (e: unknown): boolean => (e as NodeJS.ErrnoException).code === 'ENOENT';

export class NodeFileSystem implements FileSystem {
  /** `chown: false` (tests run unprivileged): owners are left as they are; modes still apply. The machine runs as root. */
  constructor(private readonly opts: { chown?: boolean } = {}) {}

  private get chowns(): boolean { return this.opts.chown !== false; }

  async readText(path: string): Promise<string | null> {
    try { return await readFile(path, 'utf8'); } catch (e) { if (missing(e)) return null; throw e; }
  }

  /** uid/gid -1 keep the caller's (the CI release job writes release.json as the runner user). */
  async writeAtomic(path: string, content: string | Uint8Array, o: { mode: number; uid: number; gid: number }): Promise<void> {
    const tmp = join(dirname(path), `.${randomBytes(6).toString('hex')}.tmp`);
    const fh = await open(tmp, 'wx', o.mode);
    try {
      await fh.writeFile(content);
      await fh.sync();
    } finally {
      await fh.close();
    }
    await chmod(tmp, o.mode);
    if (o.uid >= 0 && this.chowns) await chown(tmp, o.uid, o.gid);
    await rename(tmp, path);
  }

  async facts(path: string): Promise<FileFacts | null> {
    try {
      const s = await stat(path);
      const p = await stat(dirname(path));
      return { uid: s.uid, gid: s.gid, mode: s.mode, parentMode: p.mode };
    } catch (e) { if (missing(e)) return null; throw e; }
  }

  async ensureDir(path: string, o: { mode: number; uid: number; gid: number }): Promise<void> {
    await mkdir(path, { recursive: true, mode: o.mode });
    await chmod(path, o.mode);
    if (o.uid >= 0 && this.chowns) await chown(path, o.uid, o.gid);
  }

  async list(dir: string): Promise<string[]> {
    try { return (await readdir(dir)).sort(); } catch (e) { if (missing(e)) return []; throw e; }
  }

  /** Bytes of a file, or of every file under a directory. */
  async sizeOf(path: string): Promise<number> {
    let s;
    try { s = await lstat(path); } catch (e) { if (missing(e)) return 0; throw e; }
    if (!s.isDirectory()) return s.size;
    let total = 0;
    for (const name of await readdir(path)) total += await this.sizeOf(join(path, name));
    return total;
  }

  rename(from: string, to: string): Promise<void> { return rename(from, to); }
  remove(path: string): Promise<void> { return rm(path, { recursive: true, force: true }); }

  async diskUsage(path: string): Promise<DiskUsage> {
    let target = path;
    for (;;) {
      try { await stat(target); break; } catch (e) { if (!missing(e) || target === '/') throw e; target = dirname(target); }
    }
    const s = await statfs(target);
    const used = (s.blocks - s.bfree) * s.bsize;
    const avail = s.bavail * s.bsize;
    return { usedPct: used + avail === 0 ? 0 : (used / (used + avail)) * 100, freeBytes: avail };
  }

  async uidOf(user: string): Promise<number | null> {
    const passwd = (await this.readText('/etc/passwd')) ?? '';
    const line = passwd.split('\n').find((l) => l.startsWith(`${user}:`));
    const uid = line?.split(':')[2];
    return uid === undefined ? null : Number(uid);
  }
}

export class NodeRandom implements Random {
  hex(bytes: number): string { return randomBytes(bytes).toString('hex'); }
  base64(bytes: number): string { return randomBytes(bytes).toString('base64'); }
}

export interface ReleasePaths { releases: string; current: string; state: string; envDir: string; phoneEnv: string }

/** /opt/jeeta/releases/<tag> (the unpacked deploy bundle) and /var/lib/jeeta/ops/state.json. */
export class DiskReleaseStore implements ReleaseStore {
  /** `owner`: root on the machine; the tests pass `{ uid: -1, gid: -1 }` (keep the caller's). */
  constructor(private readonly files: NodeFileSystem, private readonly p: ReleasePaths, private readonly owner: { uid: number; gid: number } = { uid: 0, gid: 0 }) {}

  dir(tag: string): string { return `${this.p.releases}/${tag}`; }
  async exists(tag: string): Promise<boolean> { return (await this.files.readText(`${this.dir(tag)}/release.json`)) !== null; }

  async readManifest(tag: string): Promise<OpsResult<ReleaseManifest>> {
    const text = await this.files.readText(`${this.dir(tag)}/release.json`);
    if (text === null) return err(opsError('NO_MANIFEST', `${tag}: no release.json`));
    try {
      const parsed = ReleaseManifestSchema.safeParse(JSON.parse(text));
      return parsed.success ? ok(parsed.data) : err(opsError('MANIFEST_INVALID', `${tag}: release.json does not match the schema`));
    } catch {
      return err(opsError('MANIFEST_INVALID', `${tag}: release.json is not JSON`));
    }
  }

  writeImagesOverride(tag: string, text: string): Promise<void> {
    return this.files.writeAtomic(`${this.dir(tag)}/images.yaml`, text, { mode: 0o644, ...this.owner });
  }

  writeComposeEnv(tag: string, text: string): Promise<void> {
    return this.files.writeAtomic(`${this.dir(tag)}/compose.env`, text, { mode: 0o644, ...this.owner });
  }

  async linkEnvFiles(tag: string): Promise<void> {
    const envDir = `${this.dir(tag)}/deploy/env`;
    for (const t of await this.envTemplates(tag)) {
      if (t.name === 'phone') continue;
      const link = `${envDir}/${t.name}.env`;
      await rm(link, { force: true });
      await symlink(`${this.p.envDir}/${t.name}.env`, link);
    }
  }

  async envTemplates(tag: string): Promise<Array<{ name: string; text: string }>> {
    const envDir = `${this.dir(tag)}/deploy/env`;
    const out: Array<{ name: string; text: string }> = [];
    for (const f of await this.files.list(envDir)) {
      const m = /^([a-z][a-z0-9-]*)\.env\.example$/.exec(f);
      if (m?.[1] === undefined || m[1] === 'hello') continue;
      out.push({ name: m[1], text: (await this.files.readText(`${envDir}/${f}`)) ?? '' });
    }
    return out;
  }

  machineEnv(name: string): Promise<string | null> {
    return this.files.readText(name === 'phone' ? this.p.phoneEnv : `${this.p.envDir}/${name}.env`);
  }

  async activate(tag: string): Promise<void> {
    const next = `${this.p.current}.new`;
    await rm(next, { force: true });
    await symlink(this.dir(tag), next);
    await rename(next, this.p.current);
  }

  async readState(): Promise<OpsState> {
    const text = await this.files.readText(this.p.state);
    return text === null ? EMPTY_STATE : OpsStateSchema.parse(JSON.parse(text));
  }

  async writeState(s: OpsState): Promise<void> {
    await this.files.ensureDir(dirname(this.p.state), { mode: 0o700, ...this.owner });
    await this.files.writeAtomic(this.p.state, `${JSON.stringify(OpsStateSchema.parse(s), null, 2)}\n`, { mode: 0o600, ...this.owner });
  }

  async prune(keep: readonly string[]): Promise<number> {
    let removed = 0;
    for (const name of await this.files.list(this.p.releases)) {
      if (keep.includes(name)) continue;
      await rm(join(this.p.releases, name), { recursive: true, force: true });
      removed += 1;
    }
    return removed;
  }
}

/** /var/lib/jeeta/jobs/<job>.json (root:jeeta-jobs 0775 directory, 0644 files, written atomically; contracts §9.4). */
export class DirHostJobStore implements HostJobStore {
  constructor(private readonly files: NodeFileSystem, private readonly dir: string) {}

  async read(job: HostJobName): Promise<HostJobStatus | null> {
    const text = await this.files.readText(hostJobFile(this.dir, job));
    if (text === null) return null;
    try {
      const parsed = HostJobStatusSchema.safeParse(JSON.parse(text));
      return parsed.success ? parsed.data : null;
    } catch {
      return null;
    }
  }

  write(status: HostJobStatus): Promise<void> {
    return this.files.writeAtomic(hostJobFile(this.dir, status.job), `${JSON.stringify(HostJobStatusSchema.parse(status))}\n`, { mode: 0o644, uid: -1, gid: -1 });
  }
}
```

- [ ] **Step 4: Run them and see them pass**

Run: `pnpm --filter @jeeta/ops exec jest --config jest.config.cjs src/adapters/process.spec.ts src/adapters/host-files.spec.ts && pnpm typecheck && pnpm lint`
Expected: `Tests: 10 passed, 10 total` (process 4, host-files 6); type-check and lint silent.

- [ ] **Step 5: Commit**

```bash
cd ..
git add v2/deploy/ops/src/adapters/process.ts v2/deploy/ops/src/adapters/process.spec.ts v2/deploy/ops/src/adapters/host-files.ts v2/deploy/ops/src/adapters/host-files.spec.ts v2/deploy/ops/test/unit/scripted-runner.ts
git commit -m "feat(v2-ops): the shell-free process runner and the host's releases, state and host-job files"
cd v2
```

---

### Task 14: The Docker adapters — images, compose, the cluster's superuser, NATS keys

Spec §12.1 (compose, images by digest), §12.5 (one-shot steps, ordered restarts), §12.6 (`pg_basebackup` and `pg_dump`
of the one cluster); contracts §9.2 (the bootstrap pair of plan 01b, run with the password on standard input, never on a
command line, plan 01b D1), §9.5 / R4 (`docker compose -p jeeta-v2 --project-directory <release>/deploy/compose -f
compose.yaml -f images.yaml` with `JEETA_ETC` and `JEETA_IMAGE_*`), §5.1 (the nkey seeds and `nats.conf` made by the
release's `nats-provision` image — `node dist/keygen.js --dir`, `node dist/render-config.js --keys --out`, plan 01b
Task 13 — offline: `--network none`). The PostgreSQL superuser is reached only through `docker exec` on the container's
local socket. The unit test pins every argument array with a scripted runner; the Docker test runs a real compose
project and a real PostgreSQL 16 with plan 01b's bootstrap SQL.

**Files:**
- Create: `v2/deploy/ops/src/adapters/docker.ts`
- Test: `v2/deploy/ops/src/adapters/docker.spec.ts` (unit), `v2/deploy/ops/test/ops/docker.ops.spec.ts` (lane `ops`)

**Interfaces:**
- Consumes: Tasks 2, 7, 12, 13 — `imageEnvironment`, `ComposeServiceView`, the ports `ClusterDb`, `ComposeStack`, `ImageStore`, `NatsConfigStore`, `ReleaseStore`, `NatsKeyStore`, `ProcessRunner`, `RunResult`, `DiskReleaseStore`, `NodeFileSystem`, `ScriptedRunner`; plan 01a — `RUN_LABEL`, `TEST_LABEL`, `TEST_IMAGES`, `docker`, `requireDocker` (`@jeeta/test-kit`); plan 01b — `v2/deploy/postgres/init/010-<svc>.sql` (psql variable `v2_<svc>_password`).
- Produces: `interface DockerPaths { etc; natsKeys; natsConf; work }`, `class DockerImages implements ImageStore`, `class DockerCompose implements ComposeStack { constructor(run, releases, paths, project = 'jeeta-v2') }`, `composeViews(doc)`, `class DockerClusterDb implements ClusterDb { constructor(run, compose, releases) }`, `class DockerNats implements NatsConfigStore, NatsKeyStore { constructor(run, paths, writeConf) }`.

- [ ] **Step 1: Write the failing tests**

`v2/deploy/ops/src/adapters/docker.spec.ts`:

```ts
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { composeViews, DockerClusterDb, DockerCompose, DockerImages, DockerNats } from './docker';
import { DiskReleaseStore, NodeFileSystem } from './host-files';
import { sampleManifest, d } from '../../test/unit/fixtures';
import { ScriptedRunner } from '../../test/unit/scripted-runner';

const root = mkdtempSync(path.join(tmpdir(), 'jeeta-ops-docker-'));
afterAll(() => rmSync(root, { recursive: true, force: true }));
const TAG = 'jeeta2-0.2.0';
const rel = path.join(root, 'releases', TAG);
mkdirSync(path.join(rel, 'deploy', 'postgres', 'init'), { recursive: true });
writeFileSync(path.join(rel, 'release.json'), JSON.stringify(sampleManifest({ tag: TAG })));
writeFileSync(path.join(rel, 'deploy', 'postgres', 'init', '010-mail.sql'), "SELECT 'bootstrap of mail';\n");
const releases = new DiskReleaseStore(new NodeFileSystem(), { releases: path.join(root, 'releases'), current: path.join(root, 'current'), state: path.join(root, 'state.json'), envDir: path.join(root, 'env'), phoneEnv: path.join(root, 'phone.env') }, { uid: -1, gid: -1 });
const paths = { etc: '/etc/jeeta', natsKeys: path.join(root, 'keys'), natsConf: path.join(root, 'nats.conf'), work: path.join(root, 'work') };

describe('DockerCompose (R4)', () => {
  it('runs compose over the release with the images override, JEETA_ETC and one JEETA_IMAGE_* per image', async () => {
    const run = new ScriptedRunner((c) => (c.args.includes('config') ? { stdout: JSON.stringify({ services: { gateway: { image: 'x', user: '10100:10100', read_only: true, ports: [{ host_ip: '127.0.0.1' }], logging: { driver: 'json-file', options: { 'max-size': '20m', 'max-file': '5' } }, environment: { NATS_URL: 'nats://nats:4222', EMPTY: null } } } }) } : undefined));
    const compose = new DockerCompose(run, releases, paths);
    const views = await compose.config(TAG);
    expect(views).toMatchObject({ ok: true, value: [{ name: 'gateway', image: 'x', user: '10100:10100', readOnly: true, publishedHostIps: ['127.0.0.1'], logging: { driver: 'json-file', maxSize: '20m', maxFile: '5' }, environment: { NATS_URL: 'nats://nats:4222', EMPTY: '' } }] });
    const call = run.calls[0];
    expect(call?.args).toEqual(['compose', '-p', 'jeeta-v2', '--project-directory', `${rel}/deploy/compose`, '-f', `${rel}/deploy/compose/compose.yaml`, '-f', `${rel}/images.yaml`, 'config', '--format', 'json']);
    expect(call?.opts.env).toMatchObject({ JEETA_ETC: '/etc/jeeta', JEETA_IMAGE_NATS_PROVISION: `ghcr.io/acme/jeeta-v2-nats-provision@${d('a')}`, JEETA_IMAGE_AUTH_MIGRATE: `ghcr.io/acme/jeeta-v2-auth-migrate@${d('a')}` });
  });
  it('runs a one-shot step with its exit code, starts without dependencies, finds containers by the compose labels', async () => {
    const run = new ScriptedRunner((c) => (c.args.includes('bad-step') ? { code: 3, stderr: 'line 1\nmigration failed' } : c.args[0] === 'ps' ? { stdout: 'abc123\n' } : undefined));
    const compose = new DockerCompose(run, releases, paths);
    expect(await compose.runOnce(TAG, 'ok-step')).toEqual({ ok: true, value: undefined });
    expect(await compose.runOnce(TAG, 'bad-step')).toEqual({ ok: false, error: { code: 'EXIT', message: 'bad-step exited 3: migration failed' } });
    await compose.up(TAG, ['postgres'], true);
    await compose.runCommand(TAG, 'auth-migrate', ['node_modules/.bin/jeeta-migrate-down', '--steps', '1']);
    expect(await compose.containerId('postgres')).toBe('abc123');
    await compose.reloadNats();
    const tail = (i: number): string => run.calls[i]?.args.slice(9).join(' ') ?? '';
    expect([tail(0), tail(1), tail(2), tail(3)]).toEqual([
      'up --no-deps --force-recreate --exit-code-from ok-step ok-step', 'up --no-deps --force-recreate --exit-code-from bad-step bad-step',
      'up -d --no-deps --wait --wait-timeout 180 postgres', 'run --rm --no-deps auth-migrate node_modules/.bin/jeeta-migrate-down --steps 1',
    ]);
    expect(run.lines().slice(4)).toEqual([
      'ps -q --filter label=com.docker.compose.project=jeeta-v2 --filter label=com.docker.compose.service=postgres',
      'ps -q --filter label=com.docker.compose.project=jeeta-v2 --filter label=com.docker.compose.service=nats',
      'kill -s HUP abc123',
    ]);
  });
  it('reduces a resolved configuration to what the checks read', () => {
    expect(composeViews({ services: { nats: { image: 'n', volumes: [{ source: '/etc/jeeta/nats/nats.conf' }], restart: 'unless-stopped', logging: null } } })).toEqual([{
      name: 'nats', image: 'n', user: null, readOnly: false, privileged: false, networkMode: null, pid: null, capAdd: [], devices: [], restart: 'unless-stopped',
      publishedHostIps: [], volumeSources: ['/etc/jeeta/nats/nats.conf'], logging: { driver: null, maxSize: null, maxFile: null }, environment: {},
    }]);
  });
});

describe('DockerClusterDb (the superuser over the container socket only)', () => {
  const pg = (answer: (args: string[]) => string | undefined) => new ScriptedRunner((c) => (c.args[0] === 'ps' ? { stdout: 'pg1\n' } : { stdout: answer(c.args) ?? '' }));
  it('bootstraps with the generated password set as a psql variable on stdin, never on the command line', async () => {
    const run = pg(() => undefined);
    const db = new DockerClusterDb(run, new DockerCompose(run, releases, paths), releases);
    expect(await db.bootstrap(TAG, 'mail', 'not-generated')).toMatchObject({ ok: false, error: { code: 'SECRETS_INVALID' } });
    const pw = 'ab'.repeat(24);
    expect(await db.bootstrap(TAG, 'mail', pw)).toEqual({ ok: true, value: undefined });
    const call = run.calls.find((c) => c.args[0] === 'exec');
    expect(call?.args).toEqual(['exec', '-i', 'pg1', 'psql', '-U', 'postgres', '-d', 'postgres', '-v', 'ON_ERROR_STOP=1', '-q']);
    expect(call?.opts.input).toBe(`\\set v2_mail_password ${pw}\nSELECT 'bootstrap of mail';\n`);
    expect(call?.args.join(' ')).not.toContain(pw);
  });
  it('lists applied migrations (none when the table does not exist), the failed ones, and the v2 databases', async () => {
    const run = pg((args) => {
      const sql = args[args.length - 1] ?? '';
      if (sql.includes('to_regclass')) return args.includes('v2_mail') ? 't' : 'f';
      if (sql.includes('finished_at IS NULL')) return '20261010130000_broken\n';
      if (sql.includes('_prisma_migrations')) return '20261002000000_baseline\n20261010120000_add_column\n';
      if (sql.includes('pg_database')) return 'v2_auth\nv2_mail\n';
      return undefined;
    });
    const db = new DockerClusterDb(run, new DockerCompose(run, releases, paths), releases);
    expect(await db.appliedMigrations('v2_auth')).toEqual({ ok: true, value: [] });
    expect(await db.appliedMigrations('v2_mail')).toEqual({ ok: true, value: ['20261002000000_baseline', '20261010120000_add_column'] });
    expect(await db.failedMigrations('v2_auth')).toEqual({ ok: true, value: [] });
    expect(await db.failedMigrations('v2_mail')).toEqual({ ok: true, value: ['20261010130000_broken'] });
    expect(await db.databases()).toEqual({ ok: true, value: ['v2_auth', 'v2_mail'] });
  });
  it('streams pg_basebackup -Ft -X fetch and pg_dump -Fc to files', async () => {
    const run = new ScriptedRunner((c) => {
      if (c.args[0] === 'ps') return { stdout: 'pg1\n' };
      if (c.opts.stdoutFile !== undefined) writeFileSync(c.opts.stdoutFile, 'x'.repeat(10));
      return undefined;
    });
    const db = new DockerClusterDb(run, new DockerCompose(run, releases, paths), releases);
    expect(await db.basebackup(path.join(root, 'base.tar'))).toEqual({ ok: true, value: 10 });
    expect(await db.pgDump('v2_mail', path.join(root, 'mail.dump'))).toEqual({ ok: true, value: 10 });
    expect(run.calls.filter((c) => c.args[0] === 'exec').map((c) => c.args.join(' '))).toEqual([
      'exec pg1 pg_basebackup -U postgres -D - -Ft -X fetch --checkpoint=fast', 'exec pg1 pg_dump -U postgres -Fc -d v2_mail',
    ]);
  });
});

describe('DockerImages and DockerNats', () => {
  it('extracts one directory of an image through a stopped container it always removes', async () => {
    const run = new ScriptedRunner((c) => (c.args[0] === 'create' ? { stdout: 'cid9\n' } : c.args[0] === 'cp' ? { code: 1, stderr: 'no such path' } : undefined));
    const r = await new DockerImages(run).extract(`ghcr.io/acme/jeeta-v2-deploy@${d('a')}`, '/bundle', path.join(root, 'x', 'bundle'));
    expect(r).toMatchObject({ ok: false, error: { code: 'EXTRACT_FAILED' } });
    expect(run.lines()).toEqual([`create --label jeeta-v2-ops=1 ghcr.io/acme/jeeta-v2-deploy@${d('a')} /nonexistent`, `cp cid9:/bundle ${path.join(root, 'x', 'bundle')}.partial`, 'rm -f cid9']);
  });
  it('removes local images of the prefix whose digest is not kept', async () => {
    const run = new ScriptedRunner((c) => (c.args[1] === 'ls' ? { stdout: `ghcr.io/acme/jeeta-v2-auth@${d('a')}\nghcr.io/acme/jeeta-v2-auth@${d('b')}\npostgres@${d('c')}\n` } : undefined));
    expect(await new DockerImages(run).removeUnused('ghcr.io/acme/jeeta-v2-', [d('a')])).toBe(1);
    expect(run.lines().slice(1)).toEqual([`image rm ghcr.io/acme/jeeta-v2-auth@${d('b')}`]);
  });
  it('makes the keys and renders nats.conf with the release image, offline, as root', async () => {
    const run = new ScriptedRunner((c) => {
      const out = c.args.find((a) => a.endsWith(':/out'));
      if (out !== undefined) writeFileSync(path.join(out.slice(0, -':/out'.length), 'nats.conf'), 'listen: 0.0.0.0:4222\n');
      return undefined;
    });
    const nats = new DockerNats(run, paths, () => Promise.resolve());
    const image = `ghcr.io/acme/jeeta-v2-nats-provision@${d('a')}`;
    expect(await nats.ensure(image)).toEqual({ ok: true, value: undefined });
    expect(await nats.render(image)).toEqual({ ok: true, value: 'listen: 0.0.0.0:4222\n' });
    expect(run.calls[0]?.args).toEqual(['run', '--rm', '--network', 'none', '--user', '0:0', '-v', `${paths.natsKeys}:/keys`, image, 'node', 'dist/keygen.js', '--dir', '/keys']);
    expect(run.calls[1]?.args.slice(0, 7)).toEqual(['run', '--rm', '--network', 'none', '--user', '0:0', '-v']);
    expect(run.calls[1]?.args.slice(-6)).toEqual(['node', 'dist/render-config.js', '--keys', '/in/public-keys.json', '--out', '/out/nats.conf']);
    expect(await nats.current()).toBeNull();
  });
});
```

`v2/deploy/ops/test/ops/docker.ops.spec.ts`:

```ts
// The docker adapters against a real compose project and a real PostgreSQL 16 (contracts §9.2, §9.5, R4; spec §12.6):
// one-shot gating by exit code, `up --wait`, containers found by their compose labels, the bootstrap pair of plan 01b
// run with the password on standard input, migrations read back, pg_basebackup and pg_dump streamed to files.
import { execFileSync } from 'node:child_process';
import { cpSync, mkdirSync, mkdtempSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { RUN_LABEL, TEST_IMAGES, TEST_LABEL, docker, requireDocker } from '@jeeta/test-kit';
import { DockerClusterDb, DockerCompose } from '../../src/adapters/docker';
import { DiskReleaseStore, NodeFileSystem } from '../../src/adapters/host-files';
import { NodeProcessRunner } from '../../src/adapters/process';

const V2 = path.join(__dirname, '..', '..', '..', '..');
const root = mkdtempSync(path.join(tmpdir(), 'jeeta-ops-compose-'));
const TAG = 'jeeta2-0.0.1';
const rel = path.join(root, 'releases', TAG);
const PROJECT = `jeeta-v2-ops-test-${process.pid}`;
const run = new NodeProcessRunner();
const releases = new DiskReleaseStore(new NodeFileSystem(), { releases: path.join(root, 'releases'), current: path.join(root, 'current'), state: path.join(root, 'state.json'), envDir: path.join(root, 'env'), phoneEnv: path.join(root, 'phone.env') }, { uid: -1, gid: -1 });
const compose = new DockerCompose(run, releases, { etc: path.join(root, 'etc'), natsKeys: path.join(root, 'keys'), natsConf: path.join(root, 'nats.conf'), work: path.join(root, 'work') }, PROJECT);
const db = new DockerClusterDb(run, compose, releases);
const labels = `{ "${TEST_LABEL.split('=')[0]}": "1", "${RUN_LABEL.split('=')[0]}": "${RUN_LABEL.split('=')[1] ?? ''}" }`;

beforeAll(async () => {
  await requireDocker();
  mkdirSync(path.join(rel, 'deploy', 'compose'), { recursive: true });
  cpSync(path.join(V2, 'deploy', 'postgres'), path.join(rel, 'deploy', 'postgres'), { recursive: true });
  writeFileSync(path.join(rel, 'deploy', 'compose', 'compose.yaml'), [
    'services:',
    '  postgres:',
    `    image: ${TEST_IMAGES.postgres}`,
    `    labels: ${labels}`,
    '    environment: { POSTGRES_PASSWORD: test-only-not-a-secret }',
    '    healthcheck: { test: ["CMD", "pg_isready", "-h", "127.0.0.1", "-U", "postgres", "-d", "postgres"], interval: 1s, timeout: 3s, retries: 60 }',
    '  ok-step:',
    '    image: placeholder-replaced-by-images-yaml',
    `    labels: ${labels}`,
    '    entrypoint: ["sh", "-c", "exit 0"]',
    '    restart: "no"',
    '  bad-step:',
    `    image: ${TEST_IMAGES.postgres}`,
    `    labels: ${labels}`,
    '    entrypoint: ["sh", "-c", "echo migration failed >&2; exit 3"]',
    '    restart: "no"',
    '',
  ].join('\n'));
  writeFileSync(path.join(rel, 'images.yaml'), `services:\n  ok-step:\n    image: ${TEST_IMAGES.postgres}\n`);
});
afterAll(async () => {
  await docker(['compose', '-p', PROJECT, '-f', path.join(rel, 'deploy', 'compose', 'compose.yaml'), '-f', path.join(rel, 'images.yaml'), 'down', '-v'], { timeoutMs: 120_000 }).catch(() => '');
  rmSync(root, { recursive: true, force: true });
});

describe('DockerCompose against Docker Compose', () => {
  it('resolves the release with the images override', async () => {
    const views = await compose.config(TAG);
    expect(views.ok).toBe(true);
    if (!views.ok) return;
    expect(views.value.find((v) => v.name === 'ok-step')?.image).toBe(TEST_IMAGES.postgres);
  });
  it('a one-shot step reports its exit code; up --wait returns once postgres is healthy', async () => {
    expect(await compose.runOnce(TAG, 'ok-step')).toEqual({ ok: true, value: undefined });
    expect(await compose.runOnce(TAG, 'bad-step')).toMatchObject({ ok: false, error: { code: 'EXIT' } });
    expect(await compose.up(TAG, ['postgres'], true)).toEqual({ ok: true, value: undefined });
    const id = await compose.containerId('postgres');
    expect(id).not.toBeNull();
    expect(await docker(['inspect', '-f', '{{.State.Health.Status}}', id ?? ''])).toBe('healthy');
  });
});

describe('DockerClusterDb against PostgreSQL 16', () => {
  const PW = 'cd'.repeat(24);
  it('runs the bootstrap pair of plan 01b twice (idempotent) and reads the migrations back', async () => {
    expect(await db.bootstrap(TAG, 'mail', PW)).toEqual({ ok: true, value: undefined });
    expect(await db.bootstrap(TAG, 'mail', PW)).toEqual({ ok: true, value: undefined });
    expect(await db.databases()).toEqual({ ok: true, value: ['v2_mail'] });
    expect(await db.appliedMigrations('v2_mail')).toEqual({ ok: true, value: [] });
    const id = (await compose.containerId('postgres')) ?? '';
    await docker(['exec', id, 'psql', '-U', 'postgres', '-d', 'v2_mail', '-v', 'ON_ERROR_STOP=1', '-qc',
      'CREATE TABLE _prisma_migrations (migration_name text, finished_at timestamptz, rolled_back_at timestamptz); ' +
      "INSERT INTO _prisma_migrations VALUES ('20261002000000_baseline', now(), NULL), ('20261003000000_rolled', now(), now()), ('20261004000000_failed', NULL, NULL);"]);
    expect(await db.appliedMigrations('v2_mail')).toEqual({ ok: true, value: ['20261002000000_baseline'] });
    expect(await db.failedMigrations('v2_mail')).toEqual({ ok: true, value: ['20261004000000_failed'] });
  });
  it('streams a cluster-consistent physical backup (WAL included) and a logical dump to files', async () => {
    const base = path.join(root, 'base.tar');
    const r = await db.basebackup(base);
    expect(r.ok && r.value > 1_000_000).toBe(true);
    const listing = execFileSync('tar', ['-tf', base], { encoding: 'utf8' });
    expect(listing).toContain('backup_label');
    expect(listing).toMatch(/pg_wal\/[0-9A-F]{24}/);
    const dump = path.join(root, 'mail.dump');
    const d = await db.pgDump('v2_mail', dump);
    expect(d.ok && d.value === statSync(dump).size && d.value > 0).toBe(true);
  });
});
```

- [ ] **Step 2: Run them and see them fail**

Run: `pnpm --filter @jeeta/ops exec jest --config jest.config.cjs src/adapters/docker.spec.ts`
Expected: FAIL — `Cannot find module './docker' from 'src/adapters/docker.spec.ts'`.

- [ ] **Step 3: Implement**

`v2/deploy/ops/src/adapters/docker.ts`:

```ts
// v2/deploy/ops/src/adapters/docker.ts — the docker CLI behind ImageStore, ComposeStack, ClusterDb, NatsConfigStore and
// NatsKeyStore. Every call is an argument array through ProcessRunner; the postgres superuser is reached only through
// `docker exec` on the container's local socket (trust there, contracts §11 b.13), never over the network.
import { mkdir, readFile, rename, rm, stat } from 'node:fs/promises';
import { randomBytes } from 'node:crypto';
import { dirname } from 'node:path';
import { err, ok } from '@jeeta/kernel';
import type { DbServiceName } from '@jeeta/contracts';
import { imageEnvironment, type ComposeServiceView } from '../domain/compose';
import { opsError, type ClusterDb, type ComposeStack, type ImageStore, type NatsConfigStore, type OpsResult, type ReleaseStore } from '../application/ports';
import type { NatsKeyStore } from '../application/secrets.use-case';
import type { ProcessRunner, RunResult } from './process';

export interface DockerPaths {
  /** /etc/jeeta: compose files resolve `${JEETA_ETC}` from it. */
  etc: string;
  /** /etc/jeeta/nats/keys (root 0700): every nkey seed and public-keys.json. */
  natsKeys: string;
  /** /etc/jeeta/nats/nats.conf (0644: public keys only). */
  natsConf: string;
  /** /var/lib/jeeta/ops: scratch space of the ops tool (root 0700). */
  work: string;
}

const failed = (code: string, what: string, r: RunResult): OpsResult<never> =>
  err(opsError(code, `${what} exited ${r.code}${r.stderr.trim() === '' ? '' : `: ${r.stderr.trim().split('\n').slice(-1)[0] ?? ''}`.slice(0, 300)}`));

export class DockerImages implements ImageStore {
  constructor(private readonly run: ProcessRunner) {}

  async pull(ref: string): Promise<OpsResult<void>> {
    const r = await this.run.run('docker', ['pull', '-q', ref], { timeoutMs: 1_800_000 });
    return r.code === 0 ? ok(undefined) : failed('PULL_FAILED', `docker pull ${ref}`, r);
  }

  async extract(ref: string, pathInImage: string, dest: string): Promise<OpsResult<void>> {
    const created = await this.run.run('docker', ['create', '--label', 'jeeta-v2-ops=1', ref, '/nonexistent']);
    if (created.code !== 0) return failed('EXTRACT_FAILED', `docker create ${ref}`, created);
    const id = created.stdout.trim();
    const partial = `${dest}.partial`;
    try {
      await rm(partial, { recursive: true, force: true });
      await mkdir(dirname(dest), { recursive: true, mode: 0o755 });
      const copied = await this.run.run('docker', ['cp', `${id}:${pathInImage}`, partial], { timeoutMs: 600_000 });
      if (copied.code !== 0) return failed('EXTRACT_FAILED', `docker cp ${pathInImage}`, copied);
      await rename(partial, dest);
      return ok(undefined);
    } finally {
      await this.run.run('docker', ['rm', '-f', id]);
      await rm(partial, { recursive: true, force: true });
    }
  }

  async removeUnused(repositoryPrefix: string, keepDigests: readonly string[]): Promise<number> {
    const r = await this.run.run('docker', ['image', 'ls', '--digests', '--format', '{{.Repository}}@{{.Digest}}']);
    if (r.code !== 0) return 0;
    const keep = new Set(keepDigests);
    let removed = 0;
    for (const ref of new Set(r.stdout.split('\n').map((l) => l.trim()))) {
      const at = ref.indexOf('@');
      if (!ref.startsWith(repositoryPrefix) || at < 0 || !ref.slice(at + 1).startsWith('sha256:') || keep.has(ref.slice(at + 1))) continue;
      if ((await this.run.run('docker', ['image', 'rm', ref])).code === 0) removed += 1;
    }
    return removed;
  }
}

/** `docker compose -p <project>` over /opt/jeeta/releases/<tag>/deploy/compose/compose.yaml + <tag>/images.yaml (R4). */
export class DockerCompose implements ComposeStack {
  constructor(private readonly run: ProcessRunner, private readonly releases: ReleaseStore, private readonly paths: DockerPaths, private readonly project = 'jeeta-v2') {}

  private async compose(tag: string, args: readonly string[], timeoutMs = 900_000): Promise<RunResult> {
    const dir = this.releases.dir(tag);
    const manifest = await this.releases.readManifest(tag);
    const env: Record<string, string> = { JEETA_ETC: this.paths.etc, ...(manifest.ok ? imageEnvironment(manifest.value) : {}) };
    return this.run.run('docker', [
      'compose', '-p', this.project, '--project-directory', `${dir}/deploy/compose`,
      '-f', `${dir}/deploy/compose/compose.yaml`, '-f', `${dir}/images.yaml`, ...args,
    ], { env, timeoutMs });
  }

  async config(tag: string): Promise<OpsResult<ComposeServiceView[]>> {
    const r = await this.compose(tag, ['config', '--format', 'json']);
    if (r.code !== 0) return failed('COMPOSE_INVALID', 'docker compose config', r);
    try {
      return ok(composeViews(JSON.parse(r.stdout) as ComposeJson));
    } catch {
      return err(opsError('COMPOSE_INVALID', 'docker compose config printed no JSON'));
    }
  }

  async runOnce(tag: string, service: string): Promise<OpsResult<void>> {
    const r = await this.compose(tag, ['up', '--no-deps', '--force-recreate', '--exit-code-from', service, service]);
    return r.code === 0 ? ok(undefined) : failed('EXIT', `${service}`, r);
  }

  async runCommand(tag: string, service: string, command: readonly string[]): Promise<OpsResult<void>> {
    const r = await this.compose(tag, ['run', '--rm', '--no-deps', service, ...command]);
    return r.code === 0 ? ok(undefined) : failed('EXIT', `${service} ${command[0] ?? ''}`, r);
  }

  async up(tag: string, services: readonly string[], wait: boolean): Promise<OpsResult<void>> {
    const r = await this.compose(tag, ['up', '-d', '--no-deps', ...(wait ? ['--wait', '--wait-timeout', '180'] : []), ...services]);
    return r.code === 0 ? ok(undefined) : failed('UP_FAILED', `up ${services.join(',')}`, r);
  }

  async stop(tag: string, services: readonly string[]): Promise<OpsResult<void>> {
    const r = await this.compose(tag, ['stop', ...services]);
    return r.code === 0 ? ok(undefined) : failed('STOP_FAILED', `stop ${services.join(',')}`, r);
  }

  async containerId(service: string): Promise<string | null> {
    const r = await this.run.run('docker', ['ps', '-q', '--filter', `label=com.docker.compose.project=${this.project}`, '--filter', `label=com.docker.compose.service=${service}`]);
    const id = r.stdout.split('\n')[0]?.trim() ?? '';
    return r.code === 0 && id !== '' ? id : null;
  }

  async reloadNats(): Promise<OpsResult<void>> {
    const id = await this.containerId('nats');
    if (id === null) return err(opsError('HUP_FAILED', 'nats is not running'));
    const r = await this.run.run('docker', ['kill', '-s', 'HUP', id]);
    return r.code === 0 ? ok(undefined) : failed('HUP_FAILED', 'docker kill -s HUP nats', r);
  }
}

interface ComposeJson {
  services?: Record<string, {
    image?: string; user?: string; read_only?: boolean; privileged?: boolean; network_mode?: string; pid?: string;
    cap_add?: string[]; devices?: unknown[]; restart?: string; ports?: Array<{ host_ip?: string }>;
    volumes?: Array<{ source?: string }>; logging?: { driver?: string; options?: Record<string, string> } | null;
    environment?: Record<string, string | null>;
  }>;
}
export function composeViews(doc: ComposeJson): ComposeServiceView[] {
  return Object.entries(doc.services ?? {}).map(([name, s]) => ({
    name,
    image: s.image ?? '',
    user: s.user ?? null,
    readOnly: s.read_only === true,
    privileged: s.privileged === true,
    networkMode: s.network_mode ?? null,
    pid: s.pid ?? null,
    capAdd: s.cap_add ?? [],
    devices: (s.devices ?? []).map((d) => (typeof d === 'string' ? d : JSON.stringify(d))),
    restart: s.restart ?? null,
    publishedHostIps: (s.ports ?? []).map((p) => p.host_ip ?? ''),
    volumeSources: (s.volumes ?? []).map((v) => v.source ?? ''),
    logging: { driver: s.logging?.driver ?? null, maxSize: s.logging?.options?.['max-size'] ?? null, maxFile: s.logging?.options?.['max-file'] ?? null },
    environment: Object.fromEntries(Object.entries(s.environment ?? {}).map(([k, v]) => [k, v ?? ''])),
  }));
}

/** The one cluster, as its superuser over the container's local socket. */
export class DockerClusterDb implements ClusterDb {
  constructor(private readonly run: ProcessRunner, private readonly compose: DockerCompose, private readonly releases: ReleaseStore) {}

  private async pg(): Promise<string | null> {
    return this.compose.containerId('postgres');
  }
  private async psql(database: string, sql: string): Promise<OpsResult<string>> {
    const id = await this.pg();
    if (id === null) return err(opsError('PG_UNREACHABLE', 'the postgres container is not running'));
    const r = await this.run.run('docker', ['exec', id, 'psql', '-U', 'postgres', '-d', database, '-v', 'ON_ERROR_STOP=1', '-Atc', sql]);
    return r.code === 0 ? ok(r.stdout.trim()) : failed('PSQL_FAILED', `psql ${database}`, r);
  }

  async running(): Promise<boolean> {
    return (await this.pg()) !== null;
  }

  async databases(): Promise<OpsResult<string[]>> {
    const r = await this.psql('postgres', "SELECT datname FROM pg_database WHERE datname LIKE 'v2\\_%' ORDER BY 1");
    return r.ok ? ok(r.value.split('\n').filter((l) => l !== '')) : r;
  }

  async appliedMigrations(database: string): Promise<OpsResult<string[]>> {
    const exists = await this.psql(database, "SELECT to_regclass('public._prisma_migrations') IS NOT NULL");
    if (!exists.ok) return exists;
    if (exists.value !== 't') return ok([]);
    const r = await this.psql(database, 'SELECT migration_name FROM _prisma_migrations WHERE finished_at IS NOT NULL AND rolled_back_at IS NULL ORDER BY migration_name');
    return r.ok ? ok(r.value.split('\n').filter((l) => l !== '')) : r;
  }

  /** A failed `prisma migrate deploy` leaves its row started but not finished; later deploys refuse (P3009) until it is
   *  marked rolled back (UpdateUseCase's rollback does that with the service's migrate image). */
  async failedMigrations(database: string): Promise<OpsResult<string[]>> {
    const exists = await this.psql(database, "SELECT to_regclass('public._prisma_migrations') IS NOT NULL");
    if (!exists.ok) return exists;
    if (exists.value !== 't') return ok([]);
    const r = await this.psql(database, 'SELECT migration_name FROM _prisma_migrations WHERE finished_at IS NULL AND rolled_back_at IS NULL ORDER BY migration_name');
    return r.ok ? ok(r.value.split('\n').filter((l) => l !== '')) : r;
  }

  async bootstrap(tag: string, service: DbServiceName, password: string): Promise<OpsResult<void>> {
    if (!/^[0-9a-f]{48}$/.test(password)) return err(opsError('SECRETS_INVALID', `the ${service} role password is not a generated one`));
    const id = await this.pg();
    if (id === null) return err(opsError('PG_UNREACHABLE', 'the postgres container is not running'));
    const sql = await readFile(`${this.releases.dir(tag)}/deploy/postgres/init/010-${service}.sql`, 'utf8');
    const r = await this.run.run('docker', ['exec', '-i', id, 'psql', '-U', 'postgres', '-d', 'postgres', '-v', 'ON_ERROR_STOP=1', '-q'], {
      input: `\\set v2_${service}_password ${password}\n${sql}`,
    });
    return r.code === 0 ? ok(undefined) : failed('BOOTSTRAP_FAILED', `bootstrap ${service}`, r);
  }

  async basebackup(toFile: string): Promise<OpsResult<number>> {
    const id = await this.pg();
    if (id === null) return err(opsError('PG_UNREACHABLE', 'the postgres container is not running'));
    const r = await this.run.run('docker', ['exec', id, 'pg_basebackup', '-U', 'postgres', '-D', '-', '-Ft', '-X', 'fetch', '--checkpoint=fast'], { stdoutFile: toFile, timeoutMs: 3_600_000 });
    return r.code === 0 ? ok((await stat(toFile)).size) : failed('PG_BASEBACKUP_FAILED', 'pg_basebackup', r);
  }

  async pgDump(database: string, toFile: string): Promise<OpsResult<number>> {
    const id = await this.pg();
    if (id === null) return err(opsError('PG_UNREACHABLE', 'the postgres container is not running'));
    const r = await this.run.run('docker', ['exec', id, 'pg_dump', '-U', 'postgres', '-Fc', '-d', database], { stdoutFile: toFile, timeoutMs: 3_600_000 });
    return r.code === 0 ? ok((await stat(toFile)).size) : failed('PG_DUMP_FAILED', `pg_dump ${database}`, r);
  }
}

/** nats.conf and the nkey seeds, made by a release's nats-provision image (plan 01b: dist/render-config.js, dist/keygen.js). */
export class DockerNats implements NatsConfigStore, NatsKeyStore {
  constructor(private readonly run: ProcessRunner, private readonly paths: DockerPaths, private readonly writeConf: (text: string) => Promise<void>) {}

  async ensure(provisionImage: string): Promise<OpsResult<void>> {
    await mkdir(this.paths.natsKeys, { recursive: true, mode: 0o700 });
    const r = await this.run.run('docker', ['run', '--rm', '--network', 'none', '--user', '0:0', '-v', `${this.paths.natsKeys}:/keys`, provisionImage, 'node', 'dist/keygen.js', '--dir', '/keys']);
    return r.code === 0 ? ok(undefined) : failed('KEYGEN_FAILED', 'keygen', r);
  }

  async seed(user: string): Promise<string | null> {
    try {
      return (await readFile(`${this.paths.natsKeys}/${user}.nk`, 'utf8')).trim();
    } catch {
      return null;
    }
  }

  async render(provisionImage: string): Promise<OpsResult<string>> {
    const out = `${this.paths.work}/nats-render-${randomBytes(4).toString('hex')}`;
    await mkdir(out, { recursive: true, mode: 0o700 });
    try {
      const r = await this.run.run('docker', ['run', '--rm', '--network', 'none', '--user', '0:0', '-v', `${this.paths.natsKeys}/public-keys.json:/in/public-keys.json:ro`,
        '-v', `${out}:/out`, provisionImage, 'node', 'dist/render-config.js', '--keys', '/in/public-keys.json', '--out', '/out/nats.conf']);
      if (r.code !== 0) return failed('RENDER_FAILED', 'render-config', r);
      return ok(await readFile(`${out}/nats.conf`, 'utf8'));
    } finally {
      await rm(out, { recursive: true, force: true });
    }
  }

  async current(): Promise<string | null> {
    try {
      return await readFile(this.paths.natsConf, 'utf8');
    } catch {
      return null;
    }
  }

  install(text: string): Promise<void> {
    return this.writeConf(text);
  }
}
```

- [ ] **Step 4: Run them and see them pass**

Run: `pnpm --filter @jeeta/ops exec jest --config jest.config.cjs src/adapters/docker.spec.ts && pnpm build && pnpm --filter @jeeta/ops exec jest --config jest.ops.config.cjs test/ops/docker.ops.spec.ts && pnpm typecheck && pnpm lint`
Expected: `Tests: 9 passed, 9 total` (unit); then, with Docker running, `Tests: 4 passed, 4 total` (about 15 s): the images override resolved, `ok-step` exits 0 and `bad-step` is `EXIT`, PostgreSQL `healthy` after `up --wait`, the bootstrap run twice leaves exactly `v2_mail`, a rolled-back migration is not listed and a failed one is listed as failed, the physical backup holds `backup_label` and a WAL segment. Without Docker the lane fails in `beforeAll` (`requireDocker`), it never skips. `docker ps -aq --filter label=com.docker.compose.project=jeeta-v2-ops-test-<pid>` is empty afterwards.

- [ ] **Step 5: Commit**

```bash
cd ..
git add v2/deploy/ops/src/adapters/docker.ts v2/deploy/ops/src/adapters/docker.spec.ts v2/deploy/ops/test/ops/docker.ops.spec.ts
git commit -m "feat(v2-ops): docker adapters for images, compose, the cluster's superuser and the NATS keys"
cd v2
```

---

### Task 15: restic, cosign and buildx — the pinned third-party images and the release chain's adapters

Spec §12.5 ("imzalar (cosign, anahtarsız)"; "her imzayı ve imzalayan kimliği doğrular"), §12.6 (restic, encrypted
off-site copy), T19; contracts §9.6 with R3, R7, R9, D61. The machine runs restic and cosign from images pinned by
digest (versions and digests checked 2026-10-03: `restic 0.19.1 compiled with go1.26.4`, cosign `GitVersion: v3.1.3`,
distribution `3.1.2`). restic's credentials are files mounted read-only and read **inside** the container, so no
password or S3 key is ever an argument or a `docker run -e` value. The verifier checks keyless signatures against the
exact identity of R3 on the machine; a key policy exists only for the tests' loopback registry. The CI signer is the
`cosign` binary of `sigstore/cosign-installer` (Task 20); its key mode signs in tests. buildx pushes and reads the
pushed digest from its metadata file (with `--provenance=false --sbom=false` it equals the registry's digest — proven
by pulling it by digest in the test). `GitCli.isOnMain` keeps a tag on an unmerged commit from releasing.

**Files:**
- Create: `v2/deploy/ops/src/adapters/images.ts`, `v2/deploy/ops/src/adapters/restic.ts`, `v2/deploy/ops/src/adapters/signing.ts`, `v2/deploy/ops/src/adapters/buildx.ts`
- Create: `v2/deploy/ops/test/ops/support/recording-runner.ts`, `v2/deploy/ops/test/ops/support/registry.ts`
- Test: `v2/deploy/ops/src/adapters/buildx.spec.ts` (unit), `v2/deploy/ops/test/ops/restic.ops.spec.ts`, `v2/deploy/ops/test/ops/signing.ops.spec.ts` (lane `ops`)

**Interfaces:**
- Consumes: Tasks 1, 4, 7, 9, 13 — `CERTIFICATE_OIDC_ISSUER`, `certificateIdentity`, `DIGEST_RE`, `AnyImageName`, `DATA_RETENTION`, `opsError`, `ImageVerifier`, `OpsResult`, `Restic`, `ResticRepo`, `ResticSnapshot`, `ImageBuilder`, `ImageSigner`, `GitInfo`, `ProcessRunner`, `NodeProcessRunner`, `RunOptions`, `RunResult`, `ScriptedRunner`; plan 01a — `docker`, `labelArgs`, `publishedPort`, `requireDocker`.
- Produces (`images.ts`): `POSTGRES_IMAGE`, `RESTIC_IMAGE`, `COSIGN_IMAGE`, `COSIGN_UID = 65532`, `REGISTRY_IMAGE`, `POSTGRES_UID = 70`.
- Produces (`restic.ts`): `interface ResticConfig { repositories; credentialsDir; cacheDir; localRepositories?; user? }`, `class DockerRestic implements Restic { constructor(run, config) }` (code `RESTIC_FAILED`).
- Produces (`signing.ts`): `type VerifyPolicy = { kind: 'keyless'; repository } | { kind: 'key'; publicKeyFile }`, `class CosignVerifier implements ImageVerifier { constructor(run, policy, cacheDir, user?) }` (codes `SIGNATURE_INVALID`, `SIGNATURE_MISMATCH`), `class CosignSigner implements ImageSigner { constructor(run, { kind: 'keyless' } | { kind: 'key'; keyFile; password; user }) }` (code `SIGN_FAILED`).
- Produces (`buildx.ts`): `class BuildxBuilder implements ImageBuilder { constructor(run, contextDir, extraArgs = []) }` (code `BUILD_FAILED`), `class GitCli implements GitInfo { constructor(run, repoDir) }`.
- Produces (`test/ops/support/`): `class RecordingRunner implements ProcessRunner { lines }`, `me(): string` (`uid:gid`), `startRegistry(): Promise<{ host; stop() }>`, `cosignKeyPair(): Promise<{ dir; keyFile; publicKeyFile; password }>`.

- [ ] **Step 1: Write the failing tests**

`v2/deploy/ops/src/adapters/buildx.spec.ts` (a throw-away bare repository plays `origin`):

```ts
import { execFileSync } from 'node:child_process';
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { BuildxBuilder, GitCli } from './buildx';
import { NodeProcessRunner } from './process';
import { ScriptedRunner } from '../../test/unit/scripted-runner';

const root = mkdtempSync(path.join(tmpdir(), 'jeeta-ops-git-'));
afterAll(() => rmSync(root, { recursive: true, force: true }));
const git = (cwd: string, ...args: string[]): string =>
  execFileSync('git', ['-c', 'user.name=ops-test', '-c', 'user.email=ops-test@example.com', '-c', 'init.defaultBranch=main', ...args], { cwd, encoding: 'utf8' }).trim();

describe('GitCli.isOnMain (a release tag must sit on a merged commit, spec §13.3)', () => {
  it('is true for a commit of origin/main and false for a commit only on a branch', async () => {
    const origin = path.join(root, 'origin.git');
    const work = path.join(root, 'work');
    git(root, 'init', '--bare', origin);
    git(root, 'clone', origin, work);
    writeFileSync(path.join(work, 'a'), '1');
    git(work, 'add', 'a');
    git(work, 'commit', '-m', 'first');
    git(work, 'push', 'origin', 'HEAD:main');
    const onMain = git(work, 'rev-parse', 'HEAD');
    git(work, 'switch', '-c', 'feature');
    writeFileSync(path.join(work, 'b'), '2');
    git(work, 'add', 'b');
    git(work, 'commit', '-m', 'second');
    const offMain = git(work, 'rev-parse', 'HEAD');
    const cli = new GitCli(new NodeProcessRunner(), work);
    expect(await cli.isOnMain(onMain)).toBe(true);
    expect(await cli.isOnMain(offMain)).toBe(false);
  });
});

describe('BuildxBuilder', () => {
  it('builds one target, pushes every reference, and refuses a build without a pushed digest', async () => {
    const run = new ScriptedRunner();
    const r = await new BuildxBuilder(run, '/v2', ['--label', 'org.opencontainers.image.source=https://github.com/acme/repo']).build('mail', { dockerfile: 'services/mail/Dockerfile', target: 'runtime' }, ['r:t1', 'r:t2']);
    expect(r).toMatchObject({ ok: false, error: { code: 'BUILD_FAILED' } });
    const call = run.calls[0];
    expect(call?.opts.cwd).toBe('/v2');
    expect(call?.args.slice(0, 10)).toEqual(['buildx', 'build', '-f', 'services/mail/Dockerfile', '--target', 'runtime', '--provenance=false', '--sbom=false', '--push', '--metadata-file']);
    expect(call?.args.slice(11)).toEqual(['--tag', 'r:t1', '--tag', 'r:t2', '--label', 'org.opencontainers.image.source=https://github.com/acme/repo', '.']);
  });
});
```

`v2/deploy/ops/test/ops/support/recording-runner.ts`:

```ts
// The real process runner, recording every argument array (so a test can prove what never reached a command line).
import { NodeProcessRunner, type Cmd, type ProcessRunner, type RunOptions, type RunResult } from '../../../src/adapters/process';

export class RecordingRunner implements ProcessRunner {
  readonly lines: string[] = [];
  private readonly real = new NodeProcessRunner();
  run(file: string, args: readonly string[], opts?: RunOptions): Promise<RunResult> {
    this.lines.push([file, ...args].join(' '));
    return this.real.run(file, args, opts);
  }
  pipe(a: Cmd, b: Cmd, opts?: Pick<RunOptions, 'stdoutFile' | 'env' | 'timeoutMs'>): Promise<{ a: RunResult; b: RunResult }> {
    this.lines.push([a.file, ...a.args, '|', b.file, ...b.args].join(' '));
    return this.real.pipe(a, b, opts);
  }
}

/** `uid:gid` of the test process: containers that write into the test's directories run as it. */
export const me = (): string => `${process.getuid?.() ?? 0}:${process.getgid?.() ?? 0}`;
```

`v2/deploy/ops/test/ops/support/registry.ts`:

```ts
// A throw-away OCI registry on a random loopback port (Docker trusts plain HTTP on 127.0.0.0/8) and a throw-away
// cosign key pair: the release chain's tests sign and verify exactly as the machine does, with a key instead of
// GitHub's OIDC identity, which only a real tag push can give (owner's check, Task 23).
import { mkdtempSync } from 'node:fs';
import { randomBytes } from 'node:crypto';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { docker, labelArgs, publishedPort } from '@jeeta/test-kit';
import { COSIGN_IMAGE, REGISTRY_IMAGE } from '../../../src/adapters/images';
import { me } from './recording-runner';

export interface TestRegistry { host: string; stop(): Promise<void> }
export async function startRegistry(): Promise<TestRegistry> {
  const name = `jeeta-v2-ops-registry-${randomBytes(4).toString('hex')}`;
  await docker(['run', '-d', '--name', name, ...labelArgs(), '-p', '127.0.0.1::5000', REGISTRY_IMAGE], { timeoutMs: 300_000 });
  const port = await publishedPort(name, 5000);
  for (let i = 0; i < 60; i++) {
    const up = await fetch(`http://127.0.0.1:${port}/v2/`).then((r) => r.ok, () => false);
    if (up) break;
    await new Promise((r) => setTimeout(r, 500));
  }
  return { host: `127.0.0.1:${port}`, stop: async () => { await docker(['rm', '-f', '-v', name]); } };
}

export interface TestKeyPair { dir: string; keyFile: string; publicKeyFile: string; password: string }
export async function cosignKeyPair(): Promise<TestKeyPair> {
  const dir = mkdtempSync(path.join(tmpdir(), 'jeeta-ops-cosign-'));
  const password = randomBytes(12).toString('hex');
  await docker(['run', '--rm', ...labelArgs(), '--user', me(), '-e', `COSIGN_PASSWORD=${password}`, '-v', `${dir}:/w`, '-w', '/w', COSIGN_IMAGE, 'generate-key-pair']);
  return { dir, keyFile: path.join(dir, 'cosign.key'), publicKeyFile: path.join(dir, 'cosign.pub'), password };
}
```

`v2/deploy/ops/test/ops/restic.ops.spec.ts`:

```ts
// restic 0.19.1 in its pinned container against local repositories (R7): init twice, a stdin backup with tag, host and
// time, latest, dump, retention, a 5 % data check — and the repository password never on a command line (D61).
import { chmodSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { randomBytes } from 'node:crypto';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { requireDocker } from '@jeeta/test-kit';
import { DockerRestic } from '../../src/adapters/restic';
import { DATA_RETENTION } from '../../src/domain/backup-rules';
import { me, RecordingRunner } from './support/recording-runner';

const root = mkdtempSync(path.join(tmpdir(), 'jeeta-ops-restic-'));
afterAll(() => rmSync(root, { recursive: true, force: true }));
const dirs = (name: string, password: string): { credentialsDir: string } => {
  const credentialsDir = path.join(root, name);
  mkdirSync(credentialsDir, { mode: 0o700 });
  writeFileSync(path.join(credentialsDir, 'restic-password'), password, { mode: 0o400 });
  chmodSync(path.join(credentialsDir, 'restic-password'), 0o400);
  return { credentialsDir };
};
const PASSWORD = randomBytes(24).toString('hex');
const repositories = { data: path.join(root, 'data-repo'), erasure: path.join(root, 'erasure-repo') };
// The repository directories exist before the first run, owned by the test's user (Docker would create a missing
// bind-mount source as root).
for (const dir of [repositories.data, repositories.erasure, path.join(root, 'cache')]) mkdirSync(dir);
const run = new RecordingRunner();
const restic = new DockerRestic(run, { repositories, ...dirs('cred', PASSWORD), cacheDir: path.join(root, 'cache'), localRepositories: true, user: me() });

beforeAll(async () => { await requireDocker(); });

describe('DockerRestic', () => {
  it('creates both repositories once', async () => {
    expect(await restic.init('data')).toEqual({ ok: true, value: 'created' });
    expect(await restic.init('erasure')).toEqual({ ok: true, value: 'created' });
    expect(await restic.init('data')).toEqual({ ok: true, value: 'exists' });
  });
  it('backs up a file from stdin with its tag and time, finds it as the latest, dumps it byte for byte', async () => {
    const file = path.join(root, 'physical.tar');
    writeFileSync(file, randomBytes(200_000));
    const snap = await restic.backupFile('data', file, { tag: 'jeeta-physical', stdinFilename: 'physical.tar', time: '2026-10-03 04:05:00' });
    expect(snap.ok && /^[0-9a-f]{64}$/.test(snap.value.id)).toBe(true);
    const latest = await restic.latest('data', 'jeeta-physical');
    expect(latest).toMatchObject({ ok: true, value: { time: '2026-10-03T04:05:00Z' } });
    expect(await restic.latest('data', 'jeeta-logical')).toEqual({ ok: true, value: null });
    const back = path.join(root, 'back.tar');
    expect(await restic.dump('data', snap.ok ? snap.value.id : '', '/physical.tar', back)).toEqual({ ok: true, value: undefined });
    expect(readFileSync(back).equals(readFileSync(file))).toBe(true);
  });
  it('applies the retention policy, prunes, and checks a data subset', async () => {
    expect(await restic.forget('data', 'jeeta-physical', DATA_RETENTION, true)).toEqual({ ok: true, value: undefined });
    expect(await restic.check('data', '5%')).toEqual({ ok: true, value: undefined });
  });
  it('fails with RESTIC_FAILED under a wrong password, and never put a password on a command line', async () => {
    const wrong = new DockerRestic(run, { repositories, ...dirs('cred-wrong', randomBytes(24).toString('hex')), cacheDir: path.join(root, 'cache'), localRepositories: true, user: me() });
    expect(await wrong.latest('data', 'jeeta-physical')).toMatchObject({ ok: false, error: { code: 'RESTIC_FAILED' } });
    expect(run.lines.length).toBeGreaterThan(5);
    expect(run.lines.some((l) => l.includes(PASSWORD))).toBe(false);
    expect(run.lines.every((l) => l.includes('RESTIC_PASSWORD_FILE=/run/jeeta-backup/restic-password'))).toBe(true);
  });
});
```

`v2/deploy/ops/test/ops/signing.ops.spec.ts`:

```ts
// The release chain's adapters against a real registry and cosign v3.1.3 (spec §12.5, contracts §9.6, R3): buildx
// pushes and reports the registry's digest, cosign signs that digest, the verifier answers the signed digest by tag and
// by digest and refuses an unsigned image.
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { docker, requireDocker } from '@jeeta/test-kit';
import { BuildxBuilder } from '../../src/adapters/buildx';
import { CosignSigner, CosignVerifier } from '../../src/adapters/signing';
import { me, RecordingRunner } from './support/recording-runner';
import { cosignKeyPair, startRegistry, type TestKeyPair, type TestRegistry } from './support/registry';

const ctx = mkdtempSync(path.join(tmpdir(), 'jeeta-ops-signing-'));
const cache = path.join(ctx, 'cosign-cache');
const run = new RecordingRunner();
let registry: TestRegistry;
let keys: TestKeyPair;

beforeAll(async () => {
  await requireDocker();
  mkdirSync(cache);
  writeFileSync(path.join(ctx, 'Dockerfile.tiny'), 'FROM scratch AS image\nCOPY marker /marker\n');
  registry = await startRegistry();
  keys = await cosignKeyPair();
});
afterAll(async () => {
  const images = await docker(['image', 'ls', '-q', '--filter', `reference=${registry.host}/acme/*`]).catch(() => '');
  if (images !== '') await docker(['image', 'rm', '-f', ...new Set(images.split('\n'))]).catch(() => '');
  await registry.stop();
  rmSync(ctx, { recursive: true, force: true });
  rmSync(keys.dir, { recursive: true, force: true });
});

const build = async (marker: string, tag: string): Promise<string> => {
  writeFileSync(path.join(ctx, 'marker'), marker);
  const r = await new BuildxBuilder(run, ctx).build('auth', { dockerfile: 'Dockerfile.tiny', target: 'image' }, [`${registry.host}/acme/jeeta-v2-auth:${tag}`]);
  if (!r.ok) throw new Error(r.error.message);
  return r.value;
};

describe('buildx + cosign + the verifier', () => {
  it('signs the pushed digest and verifies it by digest and by tag', async () => {
    const digest = await build('signed', 'jeeta2-0.0.1');
    expect(digest).toMatch(/^sha256:[0-9a-f]{64}$/);
    await docker(['pull', '-q', `${registry.host}/acme/jeeta-v2-auth@${digest}`], { timeoutMs: 120_000 });
    const signer = new CosignSigner(run, { kind: 'key', keyFile: keys.keyFile, password: keys.password, user: me() });
    expect(await signer.sign(`${registry.host}/acme/jeeta-v2-auth@${digest}`)).toEqual({ ok: true, value: undefined });
    const verifier = new CosignVerifier(run, { kind: 'key', publicKeyFile: keys.publicKeyFile }, cache, me());
    expect(await verifier.verify(`${registry.host}/acme/jeeta-v2-auth@${digest}`, 'jeeta2-0.0.1')).toEqual({ ok: true, value: digest });
    expect(await verifier.verify(`${registry.host}/acme/jeeta-v2-auth:jeeta2-0.0.1`, 'jeeta2-0.0.1')).toEqual({ ok: true, value: digest });
  });
  it('refuses an image nobody signed', async () => {
    const digest = await build('never signed', 'jeeta2-0.0.2');
    const verifier = new CosignVerifier(run, { kind: 'key', publicKeyFile: keys.publicKeyFile }, cache, me());
    expect(await verifier.verify(`${registry.host}/acme/jeeta-v2-auth@${digest}`, 'jeeta2-0.0.2')).toMatchObject({ ok: false, error: { code: 'SIGNATURE_INVALID' } });
  });
});
```

- [ ] **Step 2: Run them and see them fail**

Run: `pnpm --filter @jeeta/ops exec jest --config jest.config.cjs src/adapters/buildx.spec.ts`
Expected: FAIL — `Cannot find module './buildx' from 'src/adapters/buildx.spec.ts'`.

- [ ] **Step 3: Implement**

`v2/deploy/ops/src/adapters/images.ts`:

```ts
// v2/deploy/ops/src/adapters/images.ts — third-party images the host tools run, pinned by digest (R9; contracts §11 a
// for postgres). Pulling by digest is what makes them trustworthy: a moved tag changes nothing here.
export const POSTGRES_IMAGE = 'postgres:16.15-alpine@sha256:721873c34ceb9f8d8fc265984940dc982404c105f19ad51be9fdc5970a6080ea';
/** restic 0.19.1 (Docker Hub index digest, read 2026-10-03). */
export const RESTIC_IMAGE = 'restic/restic:0.19.1@sha256:136600b6ff6843d61d355f7f71f460a166429f35de6fd11b568fece3c9a4d510';
/** cosign v3.1.3 (ghcr.io index digest, read 2026-10-03); its user is 65532. */
export const COSIGN_IMAGE = 'ghcr.io/sigstore/cosign/cosign:v3.1.3@sha256:9e5c2f2edc34351160407ca3416c61855bdf9403c3c5936e0f0be7fc261611b8';
export const COSIGN_UID = 65532;
/** A registry for the contract tests of the release chain (registry 3.1.2, index digest, read 2026-10-03). */
export const REGISTRY_IMAGE = 'registry:3.1.2@sha256:ddf754342cfc8acc51a56d5d0ab6af06826461864460636d8bd5c546dab2a7b8';
/** postgres:16.15-alpine runs as uid/gid 70. */
export const POSTGRES_UID = 70;
```

`v2/deploy/ops/src/adapters/restic.ts`:

```ts
// v2/deploy/ops/src/adapters/restic.ts — restic 0.19.1 in its pinned container (R7). The repository URL is not a secret
// (an S3 path); the repository password and the S3 keys are 0400 root files under /etc/jeeta/backup, mounted read-only
// and turned into the variables restic reads inside the container only, so `docker inspect` never shows them (D61).
import { err, ok } from '@jeeta/kernel';
import { opsError, type OpsResult, type Restic, type ResticRepo, type ResticSnapshot } from '../application/ports';
import { RESTIC_IMAGE } from './images';
import type { ProcessRunner, RunOptions, RunResult } from './process';

export interface ResticConfig {
  /** RESTIC_REPOSITORY and RESTIC_ERASURE_REPOSITORY of backup.env (`s3:https://…` on the machine, a local path in tests). */
  repositories: Readonly<Record<ResticRepo, string>>;
  /** Directory holding restic-password and, for S3, s3-access-key-id and s3-secret-access-key. */
  credentialsDir: string;
  cacheDir: string;
  /** Local repositories (tests) are bind-mounted at the same path. */
  localRepositories?: boolean;
  /** `--user` of the container (tests: the caller's uid:gid; the machine runs it as root). */
  user?: string;
}

const ENTRY = 'if [ -f /run/jeeta-backup/s3-access-key-id ]; then AWS_ACCESS_KEY_ID="$(cat /run/jeeta-backup/s3-access-key-id)"; '
  + 'AWS_SECRET_ACCESS_KEY="$(cat /run/jeeta-backup/s3-secret-access-key)"; export AWS_ACCESS_KEY_ID AWS_SECRET_ACCESS_KEY; fi; exec restic "$@"';

const failed = (what: string, r: RunResult): OpsResult<never> =>
  err(opsError('RESTIC_FAILED', `restic ${what} exited ${r.code}: ${r.stderr.trim().split('\n').slice(-1)[0] ?? ''}`.slice(0, 300)));
/** The drill's `check` and the daily `forget --prune` lock the data repository exclusively; an hourly upload holds a shared
 *  lock. Without a wait the second job fails at once ("repository is already locked"); restic retries for this long. */
const RETRY_LOCK = ['--retry-lock', '30m'] as const;

export class DockerRestic implements Restic {
  constructor(private readonly run: ProcessRunner, private readonly c: ResticConfig) {}

  private exec(repo: ResticRepo, args: readonly string[], opts: Pick<RunOptions, 'stdinFile' | 'stdoutFile'> = {}): Promise<RunResult> {
    const url = this.c.repositories[repo];
    const mounts = ['-v', `${this.c.credentialsDir}:/run/jeeta-backup:ro`, '-v', `${this.c.cacheDir}:/cache`];
    if (this.c.localRepositories === true) mounts.push('-v', `${url}:${url}`);
    return this.run.run('docker', [
      'run', '--rm', '-i', '--label', 'jeeta-v2-ops=1', ...(this.c.user === undefined ? [] : ['--user', this.c.user]), ...mounts,
      '-e', `RESTIC_REPOSITORY=${url}`, '-e', 'RESTIC_PASSWORD_FILE=/run/jeeta-backup/restic-password', '-e', 'RESTIC_CACHE_DIR=/cache',
      '--entrypoint', 'sh', RESTIC_IMAGE, '-c', ENTRY, 'restic', ...RETRY_LOCK, ...args,
    ], { stdinFile: opts.stdinFile, stdoutFile: opts.stdoutFile, timeoutMs: 6 * 3_600_000 });
  }

  async init(repo: ResticRepo): Promise<OpsResult<'created' | 'exists'>> {
    const probe = await this.exec(repo, ['cat', 'config']);
    if (probe.code === 0) return ok('exists');
    if (probe.code !== 10) return failed('cat config', probe);
    const r = await this.exec(repo, ['init']);
    return r.code === 0 ? ok('created') : failed('init', r);
  }

  async backupFile(repo: ResticRepo, file: string, o: { tag: string; stdinFilename: string; time: string }): Promise<OpsResult<ResticSnapshot>> {
    const r = await this.exec(repo, ['backup', '--stdin', '--stdin-filename', o.stdinFilename, '--tag', o.tag, '--host', 'jeeta-v2', '--time', o.time, '--json'], { stdinFile: file });
    if (r.code !== 0) return failed('backup', r);
    const summary = r.stdout.split('\n').map((l) => l.trim()).filter((l) => l.startsWith('{')).map((l) => JSON.parse(l) as { message_type?: string; snapshot_id?: string })
      .find((m) => m.message_type === 'summary');
    if (summary?.snapshot_id === undefined) return err(opsError('RESTIC_FAILED', 'restic backup printed no summary'));
    return ok({ id: summary.snapshot_id, time: `${o.time.replace(' ', 'T')}Z` });
  }

  async latest(repo: ResticRepo, tag: string): Promise<OpsResult<ResticSnapshot | null>> {
    const r = await this.exec(repo, ['snapshots', '--tag', tag, '--json']);
    if (r.code !== 0) return failed('snapshots', r);
    const all = (JSON.parse(r.stdout) as Array<{ id: string; time: string }>).sort((a, b) => Date.parse(a.time) - Date.parse(b.time));
    const last = all[all.length - 1];
    return ok(last === undefined ? null : { id: last.id, time: last.time });
  }

  async forget(repo: ResticRepo, tag: string, policy: readonly string[], prune: boolean): Promise<OpsResult<void>> {
    const r = await this.exec(repo, ['forget', '--tag', tag, '--group-by', 'host,tags', ...policy, ...(prune ? ['--prune'] : [])]);
    return r.code === 0 ? ok(undefined) : failed('forget', r);
  }

  async dump(repo: ResticRepo, snapshotId: string, file: string, toFile: string): Promise<OpsResult<void>> {
    const r = await this.exec(repo, ['dump', snapshotId, file], { stdoutFile: toFile });
    return r.code === 0 ? ok(undefined) : failed('dump', r);
  }

  async check(repo: ResticRepo, readDataSubset: string): Promise<OpsResult<void>> {
    const r = await this.exec(repo, ['check', `--read-data-subset=${readDataSubset}`]);
    return r.code === 0 ? ok(undefined) : failed('check', r);
  }
}
```

`v2/deploy/ops/src/adapters/signing.ts`:

```ts
// v2/deploy/ops/src/adapters/signing.ts — cosign v3.1.3 (spec §12.5, contracts §9.6, R3). On the machine the verifier
// runs the pinned cosign image and only knows the keyless policy: the signer must be the v2 workflow of the public
// repository running for exactly the tag being installed. The key policy exists for the contract tests' local registry.
// In CI the signer runs the cosign binary that sigstore/cosign-installer put on PATH, with GitHub's OIDC token.
import { err, ok } from '@jeeta/kernel';
import { CERTIFICATE_OIDC_ISSUER, certificateIdentity, DIGEST_RE } from '../domain/release';
import { opsError, type ImageVerifier, type OpsResult } from '../application/ports';
import type { ImageSigner } from '../application/release.use-case';
import { COSIGN_IMAGE } from './images';
import type { ProcessRunner, RunResult } from './process';

export type VerifyPolicy =
  | { kind: 'keyless'; repository: string }
  /** Tests only: a cosign key pair and a plain-HTTP registry on 127.0.0.1. Never wired by the CLI. */
  | { kind: 'key'; publicKeyFile: string };

const failed = (code: string, what: string, r: RunResult): OpsResult<never> =>
  err(opsError(code, `${what} exited ${r.code}: ${r.stderr.trim().split('\n').filter((l) => l.startsWith('Error')).slice(-1)[0] ?? ''}`.slice(0, 300)));

export class CosignVerifier implements ImageVerifier {
  /** `cacheDir`: cosign's TUF and key cache, writable by `user` (machine: COSIGN_UID, the image's own user; tests: the
   *  caller's `uid:gid`). */
  constructor(private readonly run: ProcessRunner, private readonly policy: VerifyPolicy, private readonly cacheDir: string, private readonly user?: string) {}

  async verify(ref: string, tag: string): Promise<OpsResult<string>> {
    const p = this.policy;
    const policyArgs = p.kind === 'keyless'
      ? ['--certificate-identity', certificateIdentity(p.repository, tag), '--certificate-oidc-issuer', CERTIFICATE_OIDC_ISSUER]
      : ['--key', '/run/cosign/cosign.pub', '--insecure-ignore-tlog', '--allow-insecure-registry'];
    const mounts = ['-v', `${this.cacheDir}:/home/cosign`, ...(p.kind === 'key' ? ['-v', `${p.publicKeyFile}:/run/cosign/cosign.pub:ro`] : [])];
    const network = p.kind === 'key' ? ['--network', 'host'] : [];
    const user = this.user === undefined ? [] : ['--user', this.user];
    const r = await this.run.run('docker', ['run', '--rm', '--label', 'jeeta-v2-ops=1', ...network, ...user, '-e', 'HOME=/home/cosign', ...mounts, COSIGN_IMAGE,
      'verify', ...policyArgs, '--output', 'json', ref], { timeoutMs: 300_000 });
    if (r.code !== 0) return failed('SIGNATURE_INVALID', `cosign verify ${ref}`, r);
    try {
      const doc = JSON.parse(r.stdout) as Array<{ critical?: { image?: { 'docker-manifest-digest'?: string } } }>;
      const digests = new Set(doc.map((s) => s.critical?.image?.['docker-manifest-digest'] ?? ''));
      const [digest] = [...digests];
      if (digests.size !== 1 || digest === undefined || !DIGEST_RE.test(digest)) return err(opsError('SIGNATURE_INVALID', `cosign verify ${ref}: no single signed digest`));
      const at = ref.lastIndexOf('@');
      if (at >= 0 && ref.slice(at + 1) !== digest) return err(opsError('SIGNATURE_MISMATCH', `cosign verified ${digest}, not ${ref.slice(at + 1)}`));
      return ok(digest);
    } catch {
      return err(opsError('SIGNATURE_INVALID', `cosign verify ${ref}: unreadable output`));
    }
  }
}

/** CI: keyless signing with the workflow's OIDC token (`id-token: write`, cosign put on PATH by
 *  sigstore/cosign-installer); tests: a throw-away key pair, run as the key file's owner (`user`). */
export class CosignSigner implements ImageSigner {
  constructor(private readonly run: ProcessRunner, private readonly mode: { kind: 'keyless' } | { kind: 'key'; keyFile: string; password: string; user: string }) {}

  async sign(ref: string): Promise<OpsResult<void>> {
    const r = this.mode.kind === 'keyless'
      ? await this.run.run('cosign', ['sign', '--yes', ref], { timeoutMs: 300_000 })
      : await this.run.run('docker', ['run', '--rm', '--label', 'jeeta-v2-ops=1', '--network', 'host', '--user', this.mode.user, '-e', 'HOME=/tmp',
        '-e', `COSIGN_PASSWORD=${this.mode.password}`, '-v', `${this.mode.keyFile}:/run/cosign/cosign.key:ro`, COSIGN_IMAGE, 'sign', '--yes',
        '--key', '/run/cosign/cosign.key', '--use-signing-config=false', '--tlog-upload=false', '--allow-insecure-registry', ref], { timeoutMs: 300_000 });
    return r.code === 0 ? ok(undefined) : failed('SIGN_FAILED', `cosign sign ${ref}`, r);
  }
}
```

`v2/deploy/ops/src/adapters/buildx.ts`:

```ts
// v2/deploy/ops/src/adapters/buildx.ts — the release job's builder (CI only): `docker buildx build --push` of one
// Dockerfile target from the v2 root, the pushed digest read from the metadata file (proven 2026-10-03: equals the
// registry's Docker-Content-Digest with --provenance=false), and the "tagged commit is on main" check.
import { mkdtemp, readFile, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { err, ok } from '@jeeta/kernel';
import { DIGEST_RE, type AnyImageName } from '../domain/release';
import { opsError, type OpsResult } from '../application/ports';
import type { GitInfo, ImageBuilder } from '../application/release.use-case';
import type { ProcessRunner } from './process';

export class BuildxBuilder implements ImageBuilder {
  /** `contextDir`: the v2 root. `extraArgs`: e.g. the optional TLS-proxy CA secret of contracts §11 e.1. */
  constructor(private readonly run: ProcessRunner, private readonly contextDir: string, private readonly extraArgs: readonly string[] = []) {}

  async build(name: AnyImageName, spec: { dockerfile: string; target: string }, refs: readonly string[]): Promise<OpsResult<string>> {
    const dir = await mkdtemp(join(tmpdir(), 'jeeta-buildx-'));
    const meta = join(dir, 'metadata.json');
    try {
      const r = await this.run.run('docker', ['buildx', 'build', '-f', spec.dockerfile, '--target', spec.target, '--provenance=false', '--sbom=false',
        '--push', '--metadata-file', meta, ...refs.flatMap((t) => ['--tag', t]), ...this.extraArgs, '.'], { cwd: this.contextDir, timeoutMs: 3_600_000 });
      if (r.code !== 0) return err(opsError('BUILD_FAILED', `${name}: docker buildx build exited ${r.code}`));
      let digest: unknown;
      try {
        digest = (JSON.parse(await readFile(meta, 'utf8')) as Record<string, unknown>)['containerimage.digest'];
      } catch {
        digest = undefined;
      }
      return typeof digest === 'string' && DIGEST_RE.test(digest) ? ok(digest) : err(opsError('BUILD_FAILED', `${name}: no pushed digest in the metadata file`));
    } finally {
      await rm(dir, { recursive: true, force: true });
    }
  }
}

export class GitCli implements GitInfo {
  constructor(private readonly run: ProcessRunner, private readonly repoDir: string) {}
  async isOnMain(commit: string): Promise<boolean> {
    const fetched = await this.run.run('git', ['fetch', '--no-tags', 'origin', 'main'], { cwd: this.repoDir, timeoutMs: 120_000 });
    if (fetched.code !== 0) return false;
    return (await this.run.run('git', ['merge-base', '--is-ancestor', commit, 'FETCH_HEAD'], { cwd: this.repoDir })).code === 0;
  }
}
```

- [ ] **Step 4: Run them and see them pass**

Run: `pnpm --filter @jeeta/ops exec jest --config jest.config.cjs src/adapters/buildx.spec.ts && pnpm --filter @jeeta/ops exec jest --config jest.ops.config.cjs test/ops/restic.ops.spec.ts test/ops/signing.ops.spec.ts && pnpm typecheck && pnpm lint`
Expected: unit `Tests: 2 passed, 2 total`; Docker lane `Tests: 6 passed, 6 total` (restic 4 — both repositories created once, a 200 kB stdin backup found as the latest at `2026-10-03T04:05:00Z` and dumped byte for byte, retention + prune + a 5 % check, a wrong password refused and the real one never on a command line; signing 2 — the pushed digest signed and verified by digest and by tag, an unsigned image refused). The images, the registry and the key pair are removed afterwards.

- [ ] **Step 5: Commit**

```bash
cd ..
git add v2/deploy/ops/src/adapters/images.ts v2/deploy/ops/src/adapters/restic.ts v2/deploy/ops/src/adapters/signing.ts v2/deploy/ops/src/adapters/buildx.ts v2/deploy/ops/src/adapters/buildx.spec.ts v2/deploy/ops/test/ops/support/recording-runner.ts v2/deploy/ops/test/ops/support/registry.ts v2/deploy/ops/test/ops/restic.ops.spec.ts v2/deploy/ops/test/ops/signing.ops.spec.ts
git commit -m "feat(v2-ops): restic, cosign and buildx adapters on pinned images, proven against a loopback registry"
cd v2
```

---

### Task 16: The phone host, the secret package, the monitor's snapshot, the host probe, the drill sandbox and the data volume

Spec §12.1 and contracts §6.5(i) / R11 (the phone release unpacked read-only under `/opt/jeeta-phone/releases/<tag>`,
migrated as `jeeta-phone` with `JEETA_PHONE_RELEASE_DIR`, `current` switched, the unit restarted), §10.2 (the secret
package: `tar | age -r <recipient>` — the plaintext never touches the disk), §6.6(g) / D225 (`GET
http://127.0.0.1:4160/snapshot`, parsed with `MonitorSnapshotSchema`), §12.6 (the drill's PostgreSQL on an
`--internal` network with no published port; the restore-hold step of the conversation image run there with
throw-away 0400 files of its uid and a URL that must name the drill's container; a real restore saves the live data
directory aside before it replaces it). The drill's restore-hold step is proven here with a stand-in image (the pinned
postgres image plus a `node` script that answers exactly the two command lines the adapter runs); the real
conversation image is plan 07's and the owner's first drill uses it.

**Files:**
- Create: `v2/deploy/ops/src/adapters/host-tools.ts`, `v2/deploy/ops/src/adapters/postgres-volumes.ts`, `v2/deploy/ops/test/ops/support/standin.ts`
- Test: `v2/deploy/ops/src/adapters/host-tools.spec.ts` (unit), `v2/deploy/ops/test/ops/tar-age.ops.spec.ts`, `v2/deploy/ops/test/ops/pg-volumes.ops.spec.ts` (lane `ops`)

**Interfaces:**
- Consumes: Tasks 4, 6, 7, 13, 15 — `DRILL_PG_READY_MS`, `ContainerFacts`, `AGE_RECIPIENT_RE`, the ports `ClusterDb`, `DrillSandbox`, `HostProbe`, `MonitorClient`, `PgDataVolume`, `PhoneHost`, `SecretPackager`, `ProcessRunner`, `NodeProcessRunner`, `POSTGRES_IMAGE`, `RecordingRunner`, `ScriptedRunner`; plan 01a — `MonitorSnapshotSchema`, `RealSleeper`, `SystemClock`, `docker`, `labelArgs`, `requireDocker`, `TEST_IMAGES`; plan 05 — `/usr/local/bin/jeeta-phone migrate up|down --steps N`; plan 07 — `node dist/composition/cli.js restore-hold --reason <text>` (works without NATS, plan 07 Task 14).
- Produces (`host-tools.ts`): `interface PhonePaths { opt; cli }`, `PHONE_PATHS`, `class SystemdPhoneHost implements PhoneHost { constructor(run, db, paths = PHONE_PATHS) }` (`activate` keeps the new and the replaced release only), `class TarAgePackager implements SecretPackager`, `class HttpMonitorClient implements MonitorClient { constructor(url = 'http://127.0.0.1:4160/snapshot') }`, `class CliHostProbe implements HostProbe { constructor(run, project = 'jeeta-v2') }`.
- Produces (`postgres-volumes.ts`): `interface DrillNames { network; volume; container; label }`, `DRILL_NAMES`, `class DockerDrillSandbox implements DrillSandbox { constructor({ run, clock, sleeper, workDir, provisionImage, restoreHoldUid, names? }) }`, `class DockerPgDataVolume implements PgDataVolume { constructor(run, volume = 'jeeta-v2_pg-data') }`.
- Produces (`test/ops/support/standin.ts`): `STANDIN_NODE`, `buildStandIn(tag?): Promise<string>`.

- [ ] **Step 1: Write the failing tests**

`v2/deploy/ops/src/adapters/host-tools.spec.ts`:

```ts
import { createServer, type Server } from 'node:http';
import { mkdirSync, mkdtempSync, readdirSync, readFileSync, readlinkSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { CliHostProbe, HttpMonitorClient, SystemdPhoneHost } from './host-tools';
import { snapshot } from '../../test/unit/fixtures';
import { ScriptedRunner } from '../../test/unit/scripted-runner';
import type { ClusterDb } from '../application/ports';

const root = mkdtempSync(path.join(tmpdir(), 'jeeta-ops-host-'));
afterAll(() => rmSync(root, { recursive: true, force: true }));

describe('HttpMonitorClient (GET /snapshot on the host loopback, D225)', () => {
  let server: Server;
  let body = '';
  let url = '';
  beforeAll(async () => {
    server = createServer((_req, res) => { res.writeHead(200, { 'content-type': 'application/json' }); res.end(body); });
    await new Promise<void>((r) => server.listen(0, '127.0.0.1', () => r()));
    const a = server.address();
    url = `http://127.0.0.1:${typeof a === 'object' && a !== null ? a.port : 0}/snapshot`;
  });
  afterAll(async () => { await new Promise<void>((r) => server.close(() => r())); });
  it('parses a MonitorSnapshot and refuses anything else', async () => {
    body = JSON.stringify(snapshot());
    expect(await new HttpMonitorClient(url).snapshot()).toEqual({ ok: true, value: snapshot() });
    body = '{"services":[]}';
    expect(await new HttpMonitorClient(url).snapshot()).toMatchObject({ ok: false, error: { code: 'MONITOR_UNREACHABLE' } });
    expect(await new HttpMonitorClient('http://127.0.0.1:1/snapshot').snapshot()).toMatchObject({ ok: false, error: { code: 'MONITOR_UNREACHABLE' } });
  });
});

describe('SystemdPhoneHost (contracts §6.5(i), R11)', () => {
  const opt = path.join(root, 'opt');
  mkdirSync(path.join(opt, 'releases'), { recursive: true });
  const db = { appliedMigrations: () => Promise.resolve({ ok: true as const, value: ['20261002000000_baseline'] }) } as unknown as ClusterDb;
  it('stages a release read-only, migrates it as jeeta-phone with JEETA_PHONE_RELEASE_DIR, activates it, restarts the unit, keeps one previous release', async () => {
    const run = new ScriptedRunner();
    const host = new SystemdPhoneHost(run, db, { opt, cli: '/usr/local/bin/jeeta-phone' });
    const src = path.join(root, 'unpacked');
    mkdirSync(path.join(src, 'dist', 'composition'), { recursive: true });
    writeFileSync(path.join(src, 'dist', 'composition', 'main.js'), '//');
    mkdirSync(path.join(opt, 'releases', '0.0.9-m1'));                 // older, e.g. plan 05's hand-installed release
    mkdirSync(path.join(opt, 'releases', 'jeeta2-0.1.0'));
    symlinkSync(path.join(opt, 'releases', 'jeeta2-0.1.0'), path.join(opt, 'current'));
    expect(await host.stage('jeeta2-0.2.0', src)).toEqual({ ok: true, value: undefined });
    expect(readFileSync(path.join(opt, 'releases', 'jeeta2-0.2.0', 'dist', 'composition', 'main.js'), 'utf8')).toBe('//');
    expect(await host.migrate('jeeta2-0.2.0', { up: true })).toEqual({ ok: true, value: undefined });
    expect(await host.migrate('jeeta2-0.2.0', { downSteps: 2 })).toEqual({ ok: true, value: undefined });
    expect(await host.activate('jeeta2-0.2.0')).toEqual({ ok: true, value: undefined });
    expect(readlinkSync(path.join(opt, 'current'))).toBe(path.join(opt, 'releases', 'jeeta2-0.2.0'));
    expect(await host.currentRelease()).toBe('jeeta2-0.2.0');
    expect(readdirSync(path.join(opt, 'releases')).sort()).toEqual(['jeeta2-0.1.0', 'jeeta2-0.2.0']);   // spec §12.1: the previous one stays
    expect(await host.appliedMigrations()).toEqual({ ok: true, value: ['20261002000000_baseline'] });
    const rel = path.join(opt, 'releases', 'jeeta2-0.2.0');
    expect(run.calls.map((c) => [c.file, ...c.args].join(' '))).toEqual([
      `chown -R root:root ${rel}.tmp`, `chmod -R u=rwX,go=rX ${rel}.tmp`,
      `runuser -u jeeta-phone -- /usr/bin/env JEETA_PHONE_RELEASE_DIR=${rel} /usr/local/bin/jeeta-phone migrate up`,
      `runuser -u jeeta-phone -- /usr/bin/env JEETA_PHONE_RELEASE_DIR=${rel} /usr/local/bin/jeeta-phone migrate down --steps 2`,
      'systemctl restart jeeta-phone.service',
    ]);
  });
});

describe('CliHostProbe', () => {
  it('reads the container facts of the compose project from docker inspect', async () => {
    const inspect = [{ Config: { User: '10120:10120', Labels: { 'com.docker.compose.service': 'mail' } }, HostConfig: { Privileged: false, NetworkMode: 'jeeta-v2', PidMode: '', ReadonlyRootfs: true, PortBindings: { '4120/tcp': [{ HostIp: '127.0.0.1' }] } }, Mounts: [{ Source: '/etc/jeeta/secrets/mail/nats_seed' }] }];
    const run = new ScriptedRunner((c) => (c.args[0] === 'ps' ? { stdout: 'id1\n' } : c.args[0] === 'inspect' ? { stdout: JSON.stringify(inspect) } : undefined));
    expect(await new CliHostProbe(run).containerFacts()).toEqual([{ service: 'mail', privileged: false, networkMode: 'jeeta-v2', pidMode: '', readonlyRootfs: true, user: '10120:10120', mountSources: ['/etc/jeeta/secrets/mail/nats_seed'], portHostIps: ['127.0.0.1'] }]);
    expect(run.lines()[0]).toBe('ps -q --filter label=com.docker.compose.project=jeeta-v2');
  });
  it('answers null for a missing command and the size of a path', async () => {
    const run = new ScriptedRunner((c) => (c.file === 'nope' ? { code: 127 } : c.file === 'du' ? { stdout: '4096\t/x\n' } : undefined));
    const probe = new CliHostProbe(run);
    expect(await probe.command('nope', [])).toBeNull();
    expect(await probe.du('/x')).toBe(4096);
  });
});
```

`v2/deploy/ops/test/ops/support/standin.ts`:

```ts
// A stand-in for the two release images the restore drill runs (the conversation image's restore-hold CLI and the
// nats-provision image's keygen): the pinned postgres image plus a `node` shell script that answers exactly the two
// command lines the adapters use. The real images are proven by plans 01b and 07; this proves the drill's wiring —
// internal network, rebuilt URL, throw-away 0400 files of the right uid, read-only root — without them.
import { chmodSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { randomBytes } from 'node:crypto';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { docker } from '@jeeta/test-kit';
import { POSTGRES_IMAGE } from '../../../src/adapters/images';

export const STANDIN_NODE = `#!/bin/sh
set -eu
case "\${1:-}" in
  dist/keygen.js)
    for u in auth mail conversation agent phone monitor gateway provisioner breakglass; do
      printf 'SU%s' "$(printf 'A%.0s' $(seq 1 56))" > "$3/$u.nk"
    done
    printf '{}' > "$3/public-keys.json" ;;
  dist/render-config.js)
    printf 'listen: 0.0.0.0:4222\\n' > "$5" ;;
  dist/composition/cli.js)
    [ "\${2:-}" = restore-hold ] && [ "\${3:-}" = --reason ] || exit 2
    psql "$(cat "$DATABASE_URL_FILE")" -v ON_ERROR_STOP=1 -qc "UPDATE settings SET \\"aiMode\\" = 'RESTORE_HOLD'" ;;
  *) exit 64 ;;
esac
`;

/** Builds the stand-in and returns its local tag. */
export async function buildStandIn(tag = `jeeta-v2-ops-standin:${randomBytes(4).toString('hex')}`): Promise<string> {
  const ctx = mkdtempSync(path.join(tmpdir(), 'jeeta-ops-standin-'));
  try {
    writeFileSync(path.join(ctx, 'node'), STANDIN_NODE);
    chmodSync(path.join(ctx, 'node'), 0o755);
    writeFileSync(path.join(ctx, 'Dockerfile'), `FROM ${POSTGRES_IMAGE} AS image\nCOPY node /usr/local/bin/node\n`);
    await docker(['build', '-q', '--target', 'image', '-t', tag, ctx], { timeoutMs: 300_000 });
    return tag;
  } finally {
    rmSync(ctx, { recursive: true, force: true });
  }
}
```

`v2/deploy/ops/test/ops/tar-age.ops.spec.ts` (needs `tar`, `age` and `age-keygen` on PATH — Ubuntu's package `age`, which the `ops` lane installs):

```ts
// The secret package (spec §10.2): `tar | age -r <offline recipient>` — the plaintext never touches the disk, and only
// the owner's private key opens it. Needs `tar`, `age` and `age-keygen` on PATH (CI installs Ubuntu's `age`).
import { execFileSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { TarAgePackager } from '../../src/adapters/host-tools';
import { AGE_RECIPIENT_RE } from '../../src/domain/secrets';
import { RecordingRunner } from './support/recording-runner';

const root = mkdtempSync(path.join(tmpdir(), 'jeeta-ops-age-'));
afterAll(() => rmSync(root, { recursive: true, force: true }));
const keygen = (file: string): string => {
  execFileSync('age-keygen', ['-o', file], { stdio: 'ignore' });
  return execFileSync('age-keygen', ['-y', file], { encoding: 'utf8' }).trim();
};

describe('TarAgePackager', () => {
  it('encrypts the tree to the recipient; only its key decrypts it; nothing else lands in the output directory', async () => {
    const etc = path.join(root, 'etc', 'jeeta');
    mkdirSync(path.join(etc, 'secrets', 'mail'), { recursive: true });
    writeFileSync(path.join(etc, 'secrets', 'mail', 'secret_keys'), 'k20261003-aaaaaa:synthetic-test-value', { mode: 0o400 });
    const owner = keygen(path.join(root, 'owner.key'));
    const stranger = keygen(path.join(root, 'stranger.key'));
    expect(AGE_RECIPIENT_RE.test(owner)).toBe(true);
    const out = path.join(root, 'out');
    mkdirSync(out);
    const run = new RecordingRunner();
    const r = await new TarAgePackager(run).pack([etc, path.join(root, 'does-not-exist')], owner, path.join(out, 'secrets.tar.age'));
    expect(r.ok && r.value > 0).toBe(true);
    expect(readdirSync(out)).toEqual(['secrets.tar.age']);
    expect(readFileSync(path.join(out, 'secrets.tar.age')).includes(Buffer.from('synthetic-test-value'))).toBe(false);
    const listing = execFileSync('sh', ['-c', `age -d -i "${path.join(root, 'owner.key')}" "${path.join(out, 'secrets.tar.age')}" | tar -tvf -`], { encoding: 'utf8' });
    expect(listing).toMatch(/r-------- .*secrets\/mail\/secret_keys/);
    expect(() => execFileSync('age', ['-d', '-i', path.join(root, 'stranger.key'), path.join(out, 'secrets.tar.age')], { stdio: 'pipe' })).toThrow();
    expect(stranger).not.toBe(owner);
    expect(run.lines).toEqual([`tar --numeric-owner -cpf - ${etc} | age -r ${owner} -o ${path.join(out, 'secrets.tar.age')}`]);
  });
  it('fails when nothing exists to package', async () => {
    const r = await new TarAgePackager(new RecordingRunner()).pack([path.join(root, 'nothing')], 'age1' + 'q'.repeat(58), path.join(root, 'x.age'));
    expect(r).toMatchObject({ ok: false, error: { code: 'SECRETS_BUNDLE_FAILED' } });
  });
});
```

`v2/deploy/ops/test/ops/pg-volumes.ops.spec.ts`:

```ts
// The drill sandbox and the live data volume against PostgreSQL 16 (spec §12.6): a physical backup restored into a
// throw-away cluster on an --internal network, every database there, the restore-hold step reaching only that cluster,
// everything removed afterwards; and a data volume saved aside, wiped and restored for a real restore.
import { execFileSync } from 'node:child_process';
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { randomBytes } from 'node:crypto';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { RealSleeper, SystemClock } from '@jeeta/kernel';
import { docker, labelArgs, requireDocker, TEST_IMAGES } from '@jeeta/test-kit';
import { DockerDrillSandbox, DockerPgDataVolume } from '../../src/adapters/postgres-volumes';
import { NodeProcessRunner } from '../../src/adapters/process';
import { buildStandIn } from './support/standin';

const V2 = path.join(__dirname, '..', '..', '..', '..');
const root = mkdtempSync(path.join(tmpdir(), 'jeeta-ops-pgvol-'));
const id = randomBytes(4).toString('hex');
const SOURCE = `jeeta-v2-ops-src-${id}`;
const LIVE_VOLUME = `jeeta-v2-ops-live-${id}`;
const names = { network: `jeeta-v2-ops-drill-net-${id}`, volume: `jeeta-v2-ops-drill-vol-${id}`, container: `jeeta-v2-ops-drill-pg-${id}`, label: `jeeta-v2-ops-drill-test=${id}` };
const run = new NodeProcessRunner();
const PW = 'ef'.repeat(24);
const uid = process.getuid?.() ?? 0;
let standIn = '';
const psql = (container: string, db: string, sql: string): string =>
  execFileSync('docker', ['exec', container, 'psql', '-U', 'postgres', '-d', db, '-v', 'ON_ERROR_STOP=1', '-Atc', sql], { encoding: 'utf8' }).trim();
const waitHealthy = async (container: string): Promise<void> => {
  for (let i = 0; i < 120; i++) {
    if ((await docker(['inspect', '-f', '{{.State.Health.Status}}', container])) === 'healthy') return;
    await new Promise((r) => setTimeout(r, 1000));
  }
  throw new Error(`${container} not healthy`);
};

beforeAll(async () => {
  await requireDocker();
  standIn = await buildStandIn();
  await docker(['run', '-d', '--name', SOURCE, ...labelArgs(), '-e', 'POSTGRES_PASSWORD=test-only-not-a-secret', '--health-cmd', 'pg_isready -h 127.0.0.1 -U postgres', '--health-interval', '1s', '--health-retries', '60', TEST_IMAGES.postgres]);
  await waitHealthy(SOURCE);
  const sql = execFileSync('cat', [path.join(V2, 'deploy', 'postgres', 'init', '010-conversation.sql')], { encoding: 'utf8' });
  execFileSync('docker', ['exec', '-i', SOURCE, 'psql', '-U', 'postgres', '-d', 'postgres', '-v', 'ON_ERROR_STOP=1', '-q'], { input: `\\set v2_conversation_password ${PW}\n${sql}` });
  psql(SOURCE, 'v2_conversation', 'SET ROLE v2_conversation; CREATE TABLE settings ("tenantId" text PRIMARY KEY, "aiMode" text NOT NULL); ' +
    "INSERT INTO settings VALUES ('01900000-0000-7000-8000-000000000001', 'ON');");
  writeFileSync(path.join(root, 'base.tar'), execFileSync('docker', ['exec', SOURCE, 'pg_basebackup', '-U', 'postgres', '-D', '-', '-Ft', '-X', 'fetch', '--checkpoint=fast'], { maxBuffer: 1024 * 1024 * 1024 }));
}, 600_000);
afterAll(async () => {
  await docker(['rm', '-f', '-v', SOURCE]).catch(() => '');
  await docker(['volume', 'rm', '-f', LIVE_VOLUME]).catch(() => '');
  if (standIn !== '') await docker(['image', 'rm', '-f', standIn]).catch(() => '');
  rmSync(root, { recursive: true, force: true });
});

describe('DockerDrillSandbox', () => {
  it('restores into an isolated cluster, holds the AI there only, and leaves nothing behind', async () => {
    const sandbox = new DockerDrillSandbox({ run, clock: new SystemClock(), sleeper: new RealSleeper(), workDir: root, provisionImage: () => Promise.resolve(standIn), restoreHoldUid: uid, names });
    await sandbox.cleanup();
    expect(await sandbox.restore(path.join(root, 'base.tar'))).toEqual({ ok: true, value: undefined });
    expect(await sandbox.start()).toEqual({ ok: true, value: undefined });
    expect(await docker(['network', 'inspect', '-f', '{{.Internal}}', names.network])).toBe('true');
    expect(await sandbox.query('postgres', "SELECT datname FROM pg_database WHERE datname LIKE 'v2\\_%'")).toEqual({ ok: true, value: 'v2_conversation' });
    const url = `postgresql://v2_conversation:${PW}@${sandbox.pgHost}:5432/v2_conversation`;
    expect(await sandbox.runRestoreHold(standIn, `postgresql://v2_conversation:${PW}@postgres:5432/v2_conversation`, 'drill')).toMatchObject({ ok: false, error: { code: 'DRILL_RESTORE_HOLD_FAILED' } });
    expect(await sandbox.runRestoreHold(standIn, url, 'drill')).toEqual({ ok: true, value: undefined });
    expect(await sandbox.query('v2_conversation', 'SELECT "aiMode" FROM settings')).toEqual({ ok: true, value: 'RESTORE_HOLD' });
    expect(psql(SOURCE, 'v2_conversation', 'SELECT "aiMode" FROM settings')).toBe('ON');
    await sandbox.cleanup();
    expect(await docker(['ps', '-aq', '--filter', `label=${names.label}`])).toBe('');
    expect(await docker(['volume', 'ls', '-q', '--filter', `name=${names.volume}`])).toBe('');
  });
  it('reports a cluster that cannot start (incompatible data directory) and still cleans up', async () => {
    const sandbox = new DockerDrillSandbox({ run, clock: new SystemClock(), sleeper: new RealSleeper(), workDir: root, provisionImage: () => Promise.resolve(standIn), restoreHoldUid: uid, names });
    const bad = path.join(root, 'bad');
    execFileSync('mkdir', ['-p', bad]);
    writeFileSync(path.join(bad, 'PG_VERSION'), '99\n');
    execFileSync('tar', ['-C', bad, '-cf', path.join(root, 'bad.tar'), 'PG_VERSION']);
    await sandbox.cleanup();
    expect(await sandbox.restore(path.join(root, 'bad.tar'))).toEqual({ ok: true, value: undefined });
    expect(await sandbox.start()).toMatchObject({ ok: false, error: { code: 'DRILL_RESTORE_FAILED' } });
    await sandbox.cleanup();
    expect(await docker(['ps', '-aq', '--filter', `label=${names.label}`])).toBe('');
  });
});

describe('DockerPgDataVolume', () => {
  it('saves the current data directory aside, wipes it, and restores the physical backup into it', async () => {
    await docker(['volume', 'create', ...labelArgs(), LIVE_VOLUME]);
    const live = `jeeta-v2-ops-live-pg-${id}`;
    await docker(['run', '-d', '--name', live, ...labelArgs(), '-v', `${LIVE_VOLUME}:/var/lib/postgresql/data`, '-e', 'POSTGRES_PASSWORD=test-only-not-a-secret', '--health-cmd', 'pg_isready -h 127.0.0.1 -U postgres', '--health-interval', '1s', '--health-retries', '60', TEST_IMAGES.postgres]);
    await waitHealthy(live);
    psql(live, 'postgres', 'CREATE DATABASE v2_before_restore');
    await docker(['rm', '-f', live]);
    const volume = new DockerPgDataVolume(run, LIVE_VOLUME);
    expect(await volume.saveAndWipe(path.join(root, 'pre-restore.tar'))).toEqual({ ok: true, value: undefined });
    expect(execFileSync('tar', ['-tf', path.join(root, 'pre-restore.tar')], { encoding: 'utf8' })).toContain('PG_VERSION');
    expect(await docker(['run', '--rm', ...labelArgs(), '-v', `${LIVE_VOLUME}:/d`, '--entrypoint', 'ls', TEST_IMAGES.postgres, '-A', '/d'])).toBe('');
    expect(await volume.restore(path.join(root, 'base.tar'))).toEqual({ ok: true, value: undefined });
    await docker(['run', '-d', '--name', live, ...labelArgs(), '-v', `${LIVE_VOLUME}:/var/lib/postgresql/data`, '--health-cmd', 'pg_isready -h 127.0.0.1 -U postgres', '--health-interval', '1s', '--health-retries', '60', TEST_IMAGES.postgres]);
    await waitHealthy(live);
    expect(psql(live, 'postgres', "SELECT string_agg(datname, ',' ORDER BY datname) FROM pg_database WHERE datname LIKE 'v2\\_%'")).toBe('v2_conversation');
    await docker(['rm', '-f', live]);
  });
});
```

- [ ] **Step 2: Run them and see them fail**

Run: `pnpm --filter @jeeta/ops exec jest --config jest.config.cjs src/adapters/host-tools.spec.ts`
Expected: FAIL — `Cannot find module './host-tools' from 'src/adapters/host-tools.spec.ts'`.

- [ ] **Step 3: Implement**

`v2/deploy/ops/src/adapters/host-tools.ts`:

```ts
// v2/deploy/ops/src/adapters/host-tools.ts — the remaining host adapters: the phone host stack of plan 05 (PhoneHost,
// contracts §6.5(i)), tar + age for the secret package (SecretPackager, spec §10.2), the monitor's snapshot over the
// host loopback (MonitorClient, contracts §6.6(g)) and the commands the security audit reads (HostProbe).
import { cp, readdir, readlink, rename, rm, stat, symlink } from 'node:fs/promises';
import { err, ok } from '@jeeta/kernel';
import { MonitorSnapshotSchema, type MonitorSnapshot } from '@jeeta/contracts';
import type { ContainerFacts } from '../domain/audit';
import { opsError, type ClusterDb, type HostProbe, type MonitorClient, type OpsResult, type PhoneHost, type SecretPackager } from '../application/ports';
import type { ProcessRunner, RunResult } from './process';

const failed = (code: string, what: string, r: RunResult): OpsResult<never> =>
  err(opsError(code, `${what} exited ${r.code}: ${r.stderr.trim().split('\n').slice(-1)[0] ?? ''}`.slice(0, 300)));
const exists = async (p: string): Promise<boolean> => stat(p).then(() => true, () => false);

export interface PhonePaths { opt: string; cli: string }
export const PHONE_PATHS: PhonePaths = { opt: '/opt/jeeta-phone', cli: '/usr/local/bin/jeeta-phone' };

export class SystemdPhoneHost implements PhoneHost {
  constructor(private readonly run: ProcessRunner, private readonly db: ClusterDb, private readonly p: PhonePaths = PHONE_PATHS) {}

  async installed(): Promise<boolean> {
    return (await exists(this.p.cli)) && (await this.run.run('getent', ['passwd', 'jeeta-phone'])).code === 0;
  }

  async currentRelease(): Promise<string | null> {
    try { return (await readlink(`${this.p.opt}/current`)).split('/').pop() ?? null; } catch { return null; }
  }

  async stage(name: string, fromDir: string): Promise<OpsResult<void>> {
    const rel = `${this.p.opt}/releases/${name}`;
    if (await exists(rel)) return ok(undefined);
    await rm(`${rel}.tmp`, { recursive: true, force: true });
    await cp(fromDir, `${rel}.tmp`, { recursive: true, verbatimSymlinks: true });
    const own = await this.run.run('chown', ['-R', 'root:root', `${rel}.tmp`]);
    const mode = await this.run.run('chmod', ['-R', 'u=rwX,go=rX', `${rel}.tmp`]);
    if (own.code !== 0 || mode.code !== 0) return failed('STAGE_FAILED', 'chown/chmod of the phone release', own.code !== 0 ? own : mode);
    await rename(`${rel}.tmp`, rel);
    return ok(undefined);
  }

  async migrate(name: string, direction: { up: true } | { downSteps: number }): Promise<OpsResult<void>> {
    const args = 'up' in direction ? ['migrate', 'up'] : ['migrate', 'down', '--steps', String(direction.downSteps)];
    const r = await this.run.run('runuser', ['-u', 'jeeta-phone', '--', '/usr/bin/env', `JEETA_PHONE_RELEASE_DIR=${this.p.opt}/releases/${name}`, this.p.cli, ...args], { timeoutMs: 600_000 });
    return r.code === 0 ? ok(undefined) : failed('EXIT', `jeeta-phone ${args.join(' ')}`, r);
  }

  appliedMigrations(): Promise<OpsResult<string[]>> {
    return this.db.appliedMigrations('v2_phone');
  }

  /** Switches `current`, restarts the unit, and keeps only `name` and the release it replaced (spec §12.1 "bir önceki
   *  sürümü geri dönüş için saklar"): every release is a full Node tree, and the one disk must not fill silently (§9.7). */
  async activate(name: string): Promise<OpsResult<void>> {
    const before = await this.currentRelease();
    const next = `${this.p.opt}/current.new`;
    await rm(next, { force: true });
    await symlink(`${this.p.opt}/releases/${name}`, next);
    await rename(next, `${this.p.opt}/current`);
    const r = await this.run.run('systemctl', ['restart', 'jeeta-phone.service']);
    if (r.code !== 0) return failed('ACTIVATE_FAILED', 'systemctl restart jeeta-phone', r);
    for (const entry of await readdir(`${this.p.opt}/releases`).catch(() => [] as string[])) {
      if (entry === name || entry === before || entry.endsWith('.tmp')) continue;
      await rm(`${this.p.opt}/releases/${entry}`, { recursive: true, force: true });
    }
    return ok(undefined);
  }

  async stop(): Promise<OpsResult<void>> {
    const r = await this.run.run('systemctl', ['stop', 'jeeta-phone.service']);
    return r.code === 0 ? ok(undefined) : failed('STOP_FAILED', 'systemctl stop jeeta-phone', r);
  }
}

/** `tar --numeric-owner -cpf - <paths> | age -r <recipient> -o <file>`: the plaintext never touches the disk. */
export class TarAgePackager implements SecretPackager {
  constructor(private readonly run: ProcessRunner) {}

  async pack(paths: readonly string[], recipient: string, toFile: string): Promise<OpsResult<number>> {
    const present: string[] = [];
    for (const p of paths) if (await exists(p)) present.push(p);
    if (present.length === 0) return err(opsError('SECRETS_BUNDLE_FAILED', 'nothing to package'));
    const r = await this.run.pipe({ file: 'tar', args: ['--numeric-owner', '-cpf', '-', ...present] }, { file: 'age', args: ['-r', recipient, '-o', toFile] });
    if (r.a.code !== 0) return failed('SECRETS_BUNDLE_FAILED', 'tar', r.a);
    if (r.b.code !== 0) return failed('SECRETS_BUNDLE_FAILED', 'age', r.b);
    return ok((await stat(toFile)).size);
  }

  async tarDir(dir: string, toFile: string): Promise<OpsResult<number>> {
    const r = await this.run.run('tar', ['-C', dir, '-cf', toFile, '.']);
    return r.code === 0 ? ok((await stat(toFile)).size) : failed('TAR_FAILED', 'tar', r);
  }
}

/** GET http://127.0.0.1:4160/snapshot (no auth: host loopback, D225). */
export class HttpMonitorClient implements MonitorClient {
  constructor(private readonly url = 'http://127.0.0.1:4160/snapshot') {}

  async snapshot(): Promise<OpsResult<MonitorSnapshot>> {
    try {
      const res = await fetch(this.url, { signal: AbortSignal.timeout(5_000) });
      if (!res.ok) return err(opsError('MONITOR_UNREACHABLE', `GET /snapshot answered ${res.status}`));
      const parsed = MonitorSnapshotSchema.safeParse(await res.json());
      return parsed.success ? ok(parsed.data) : err(opsError('MONITOR_UNREACHABLE', 'GET /snapshot is not a MonitorSnapshot'));
    } catch {
      return err(opsError('MONITOR_UNREACHABLE', `no answer from ${this.url}`));
    }
  }
}

interface InspectJson {
  Config?: { User?: string; Labels?: Record<string, string> };
  HostConfig?: { Privileged?: boolean; NetworkMode?: string; PidMode?: string; ReadonlyRootfs?: boolean; PortBindings?: Record<string, Array<{ HostIp?: string }> | null> | null };
  Mounts?: Array<{ Source?: string }>;
}

export class CliHostProbe implements HostProbe {
  constructor(private readonly run: ProcessRunner, private readonly project = 'jeeta-v2') {}

  async command(file: string, args: readonly string[]): Promise<string | null> {
    const r = await this.run.run(file, args, { timeoutMs: 30_000 });
    return r.code === 127 ? null : r.stdout;
  }

  async file(path: string): Promise<string | null> {
    const r = await this.run.run('cat', [path]);
    return r.code === 0 ? r.stdout : null;
  }

  async http(url: string): Promise<{ status: number; headers: Record<string, string>; body: string } | null> {
    try {
      const res = await fetch(url, { signal: AbortSignal.timeout(5_000), redirect: 'manual' });
      const headers: Record<string, string> = {};
      res.headers.forEach((v, k) => { headers[k] = v; });
      return { status: res.status, headers, body: await res.text() };
    } catch {
      return null;
    }
  }

  async containerFacts(): Promise<ContainerFacts[]> {
    const ids = (await this.run.run('docker', ['ps', '-q', '--filter', `label=com.docker.compose.project=${this.project}`])).stdout.split('\n').filter((l) => l.trim() !== '');
    if (ids.length === 0) return [];
    const r = await this.run.run('docker', ['inspect', ...ids]);
    if (r.code !== 0) return [];
    return (JSON.parse(r.stdout) as InspectJson[]).map((c) => ({
      service: c.Config?.Labels?.['com.docker.compose.service'] ?? '?',
      privileged: c.HostConfig?.Privileged === true,
      networkMode: c.HostConfig?.NetworkMode ?? '',
      pidMode: c.HostConfig?.PidMode ?? '',
      readonlyRootfs: c.HostConfig?.ReadonlyRootfs === true,
      user: c.Config?.User ?? '',
      mountSources: (c.Mounts ?? []).map((m) => m.Source ?? ''),
      portHostIps: Object.values(c.HostConfig?.PortBindings ?? {}).flatMap((b) => (b ?? []).map((x) => x.HostIp ?? '')),
    }));
  }

  async du(path: string): Promise<number | null> {
    const r = await this.run.run('du', ['-sb', path]);
    const n = Number(r.stdout.split(/\s/)[0]);
    return r.code === 0 && Number.isFinite(n) ? n : null;
  }

  async containerLogSizes(): Promise<Array<{ container: string; bytes: number }>> {
    const ids = (await this.run.run('docker', ['ps', '-aq', '--filter', `label=com.docker.compose.project=${this.project}`])).stdout.split('\n').filter((l) => l.trim() !== '');
    const out: Array<{ container: string; bytes: number }> = [];
    for (const id of ids) {
      const r = await this.run.run('docker', ['inspect', '-f', '{{.Name}}|{{.LogPath}}', id]);
      const [name, logPath] = r.stdout.trim().split('|');
      if (name === undefined || logPath === undefined || logPath === '') continue;
      let bytes = 0;
      for (const f of [logPath, ...[1, 2, 3, 4].map((n) => `${logPath}.${n}`)]) bytes += await stat(f).then((s) => s.size, () => 0);
      out.push({ container: name.replace(/^\//, ''), bytes });
    }
    return out;
  }
}
```

`v2/deploy/ops/src/adapters/postgres-volumes.ts`:

```ts
// v2/deploy/ops/src/adapters/postgres-volumes.ts — PostgreSQL data directories outside the running stack: the restore
// drill's throw-away cluster (labels jeeta-v2-drill=1, an --internal network, no published port, spec §12.6) and the
// live `jeeta-v2_pg-data` volume a real restore replaces. Everything runs the pinned postgres image.
import { randomBytes } from 'node:crypto';
import { chown, mkdir, readFile, rm, writeFile } from 'node:fs/promises';
import { err, ok, type Sleeper, type Clock } from '@jeeta/kernel';
import { DRILL_PG_READY_MS } from '../domain/backup-rules';
import { opsError, type DrillSandbox, type OpsResult, type PgDataVolume } from '../application/ports';
import { POSTGRES_IMAGE } from './images';
import type { ProcessRunner, RunResult } from './process';

const DATA = '/var/lib/postgresql/data';
const failed = (code: string, what: string, r: RunResult): OpsResult<never> =>
  err(opsError(code, `${what} exited ${r.code}: ${r.stderr.trim().split('\n').slice(-1)[0] ?? ''}`.slice(0, 300)));

/** Untars a physical backup (pg_basebackup -Ft -X fetch) into a volume as the postgres user (uid 70). */
async function untarInto(run: ProcessRunner, volume: string, tar: string, labels: readonly string[]): Promise<RunResult> {
  return run.run('docker', ['run', '--rm', '-i', ...labels, '--network', 'none', '-v', `${volume}:${DATA}`, '--entrypoint', 'sh', POSTGRES_IMAGE, '-c',
    `chown postgres:postgres ${DATA} && chmod 0700 ${DATA} && su-exec postgres tar -x -C ${DATA}`], { stdinFile: tar, timeoutMs: 3_600_000 });
}

export interface DrillNames { network: string; volume: string; container: string; label: string }
export const DRILL_NAMES: DrillNames = { network: 'jeeta-v2-drill', volume: 'jeeta-v2-drill-pgdata', container: 'jeeta-v2-drill-pg', label: 'jeeta-v2-drill=1' };

export class DockerDrillSandbox implements DrillSandbox {
  readonly pgHost: string;

  constructor(private readonly d: {
    run: ProcessRunner; clock: Clock; sleeper: Sleeper; workDir: string;
    /** The nats-provision image of the active release (its keygen makes the throw-away seed). */
    provisionImage: () => Promise<string | null>;
    /** uid the conversation image runs as (contracts §9.5: 10140); the restore-hold step's files belong to it. */
    restoreHoldUid: number;
    names?: DrillNames;
  }) {
    this.pgHost = (d.names ?? DRILL_NAMES).container;
  }

  private get n(): DrillNames { return this.d.names ?? DRILL_NAMES; }
  private labels(): string[] { return ['--label', this.n.label]; }

  async cleanup(): Promise<void> {
    const { run } = this.d;
    const ids = (await run.run('docker', ['ps', '-aq', '--filter', `label=${this.n.label}`])).stdout.split('\n').filter((l) => l.trim() !== '');
    if (ids.length > 0) await run.run('docker', ['rm', '-f', '-v', ...ids]);
    await run.run('docker', ['volume', 'rm', '-f', this.n.volume]);
    await run.run('docker', ['network', 'rm', this.n.network]);
    await rm(`${this.d.workDir}/restore-hold`, { recursive: true, force: true });
  }

  async restore(physicalTar: string): Promise<OpsResult<void>> {
    const { run } = this.d;
    const net = await run.run('docker', ['network', 'create', '--internal', ...this.labels(), this.n.network]);
    if (net.code !== 0) return failed('DRILL_RESTORE_FAILED', 'docker network create', net);
    const vol = await run.run('docker', ['volume', 'create', ...this.labels(), this.n.volume]);
    if (vol.code !== 0) return failed('DRILL_RESTORE_FAILED', 'docker volume create', vol);
    const r = await untarInto(run, this.n.volume, physicalTar, this.labels());
    return r.code === 0 ? ok(undefined) : failed('DRILL_RESTORE_FAILED', 'untar', r);
  }

  async start(): Promise<OpsResult<void>> {
    const { run, clock, sleeper } = this.d;
    const r = await run.run('docker', ['run', '-d', '--name', this.n.container, ...this.labels(), '--network', this.n.network, '-v', `${this.n.volume}:${DATA}`,
      '--health-cmd', 'pg_isready -U postgres', '--health-interval', '2s', '--health-timeout', '5s', '--health-retries', '150', POSTGRES_IMAGE]);
    if (r.code !== 0) return failed('DRILL_RESTORE_FAILED', 'docker run postgres', r);
    const deadline = clock.monotonicMs() + DRILL_PG_READY_MS;
    while (clock.monotonicMs() < deadline) {
      const h = await run.run('docker', ['inspect', '-f', '{{.State.Status}}/{{.State.Health.Status}}', this.n.container]);
      const state = h.stdout.trim();
      if (state === 'running/healthy') return ok(undefined);
      if (state.startsWith('exited') || state.startsWith('dead')) return err(opsError('DRILL_RESTORE_FAILED', `the drill's postgres stopped (${state})`));
      await sleeper.sleep(2_000);
    }
    return err(opsError('DRILL_RESTORE_FAILED', `the drill's postgres was not healthy within ${DRILL_PG_READY_MS} ms`));
  }

  async query(database: string, sql: string): Promise<OpsResult<string>> {
    const r = await this.d.run.run('docker', ['exec', this.n.container, 'psql', '-U', 'postgres', '-d', database, '-v', 'ON_ERROR_STOP=1', '-Atc', sql]);
    return r.code === 0 ? ok(r.stdout.trim()) : failed('DRILL_VERIFY_FAILED', `psql ${database}`, r);
  }

  /** The conversation image's restore-hold CLI (plan 07, D175) on the internal drill network only: NATS cannot be
   *  reached (the CLI then works offline), the database URL names the drill's container, and the seed and key ring are
   *  throw-away values made for this run — no production credential leaves its file. */
  async runRestoreHold(conversationImage: string, databaseUrl: string, reason: string): Promise<OpsResult<void>> {
    const { run, restoreHoldUid } = this.d;
    if (new URL(databaseUrl).hostname !== this.n.container) return err(opsError('DRILL_RESTORE_HOLD_FAILED', 'the URL does not name the drill database'));
    const provision = await this.d.provisionImage();
    if (provision === null) return err(opsError('DRILL_RESTORE_HOLD_FAILED', 'no active release'));
    const dir = `${this.d.workDir}/restore-hold`;
    const keys = `${dir}/keys`;
    await rm(dir, { recursive: true, force: true });
    await mkdir(keys, { recursive: true, mode: 0o700 });
    const uid = process.getuid?.() ?? 0;
    const made = await run.run('docker', ['run', '--rm', '--network', 'none', '--user', `${uid}:${uid}`, '-v', `${keys}:/keys`, provision, 'node', 'dist/keygen.js', '--dir', '/keys']);
    if (made.code !== 0) return failed('DRILL_RESTORE_HOLD_FAILED', 'keygen', made);
    const seed = (await readFile(`${keys}/conversation.nk`, 'utf8')).trim();
    const files: Record<string, string> = { database_url: databaseUrl, nats_seed: seed, secret_keys: `drill:${randomBytes(32).toString('base64')}` };
    const mounted = `${dir}/run`;
    await mkdir(mounted, { recursive: true, mode: 0o700 });
    for (const [name, content] of Object.entries(files)) {
      await writeFile(`${mounted}/${name}`, content, { mode: 0o400 });
      await chown(`${mounted}/${name}`, restoreHoldUid, restoreHoldUid);
    }
    await chown(mounted, restoreHoldUid, restoreHoldUid);
    try {
      const r = await run.run('docker', ['run', '--rm', ...this.labels(), '--network', this.n.network, '--user', `${restoreHoldUid}:${restoreHoldUid}`, '--read-only',
        '--tmpfs', '/tmp', '-v', `${mounted}:/run/drill:ro`, '-e', 'DATABASE_URL_FILE=/run/drill/database_url', '-e', 'NATS_URL=nats://nats.invalid:4222',
        '-e', 'NATS_NKEY_SEED_FILE=/run/drill/nats_seed', '-e', 'CONV_SECRET_KEYS_FILE=/run/drill/secret_keys', '-e', 'APP_VERSION=restore-drill',
        conversationImage, 'node', 'dist/composition/cli.js', 'restore-hold', '--reason', reason], { timeoutMs: 180_000 });
      return r.code === 0 ? ok(undefined) : failed('DRILL_RESTORE_HOLD_FAILED', 'restore-hold', r);
    } finally {
      await rm(dir, { recursive: true, force: true });
    }
  }
}

/** The live data volume (compose project jeeta-v2, volume pg-data). Only a stopped postgres may be touched. */
export class DockerPgDataVolume implements PgDataVolume {
  constructor(private readonly run: ProcessRunner, private readonly volume = 'jeeta-v2_pg-data') {}

  async saveAndWipe(saveTo: string): Promise<OpsResult<void>> {
    const dir = saveTo.slice(0, saveTo.lastIndexOf('/'));
    const file = saveTo.slice(saveTo.lastIndexOf('/') + 1);
    const r = await this.run.run('docker', ['run', '--rm', '--network', 'none', '-v', `${this.volume}:${DATA}`, '-v', `${dir}:/save`, '--entrypoint', 'sh', POSTGRES_IMAGE, '-c',
      `tar -C ${DATA} -cf /save/${file} . && find ${DATA} -mindepth 1 -delete`], { timeoutMs: 3_600_000 });
    return r.code === 0 ? ok(undefined) : failed('RESTORE_FAILED', 'save the current data directory', r);
  }

  async restore(physicalTar: string): Promise<OpsResult<void>> {
    const r = await untarInto(this.run, this.volume, physicalTar, []);
    return r.code === 0 ? ok(undefined) : failed('RESTORE_FAILED', 'untar into pg-data', r);
  }
}
```

- [ ] **Step 4: Run them and see them pass**

Run: `pnpm --filter @jeeta/ops exec jest --config jest.config.cjs src/adapters/host-tools.spec.ts && pnpm --filter @jeeta/ops exec jest --config jest.ops.config.cjs test/ops/tar-age.ops.spec.ts test/ops/pg-volumes.ops.spec.ts && pnpm typecheck && pnpm lint`
Expected: unit `Tests: 4 passed, 4 total`; Docker lane `Tests: 5 passed, 5 total` (about 30 s): the package opens only with the owner's key and its plaintext never lands in the output directory; the drill sandbox restores the backup on an internal network, refuses a URL that does not name its own container, holds the AI there while the source cluster stays `ON`, reports a data directory PostgreSQL cannot start, and leaves no container or volume behind; the live volume is saved aside, wiped and restored. Without `age` the tar/age suite fails with `spawnSync age-keygen ENOENT` — install it (`sudo apt-get install age`), never skip.

- [ ] **Step 5: Commit**

```bash
cd ..
git add v2/deploy/ops/src/adapters/host-tools.ts v2/deploy/ops/src/adapters/host-tools.spec.ts v2/deploy/ops/src/adapters/postgres-volumes.ts v2/deploy/ops/test/ops/support/standin.ts v2/deploy/ops/test/ops/tar-age.ops.spec.ts v2/deploy/ops/test/ops/pg-volumes.ops.spec.ts
git commit -m "feat(v2-ops): phone host, secret package, monitor snapshot, host probe, drill sandbox and data volume adapters"
cd v2
```

---

### Task 17: `jeeta-ops` — the composition root, the host layout, the configuration files and the layering rule

Spec §6.1 (`process.env` and wiring only in the composition), T18 (no secret in a configuration file), §12.5, §12.6;
contracts R5 (host layout), R10. One CLI binds every port to its adapter. Two small configuration files, both free of
secrets: `/etc/jeeta/ops/ops.env` (`JEETA_REGISTRY`, `JEETA_REPOSITORY`) and `/etc/jeeta/backup/backup.env` (the two
repositories and the age recipient); a parse error names keys, never values. `jeeta-ops status` prints the installed
releases and the last run of every host job for the daily check. The cosign cache directory is owned by the image's own
user (65532) before the first verification. The layering test proves the hexagonal rule on planted sources first, then
on the package.

| Command | Use case / adapter |
|---|---|
| `status` | `DiskReleaseStore.readState`, `DirHostJobStore` |
| `fetch <tag>` | `FetchReleaseUseCase` (Task 7) |
| `update <tag> [--first-install] [--rehearse-rollback]` | `UpdateUseCase` (Task 8) — run through `/opt/jeeta/bin/update.sh` |
| `secrets init [--release <tag>]` \| `check` \| `put <id>` | `SecretsUseCase` (Task 12) |
| `env init` \| `check` `[--release <tag>]` (default: the current release) | `EnvUseCase` (Task 12) |
| `backup init` \| `physical` \| `logical` \| `offsite` \| `erasure-log` | `DockerRestic.init`, `BackupUseCases` (Task 10) — the systemd units of Task 19 |
| `drill` | `DrillUseCase` (Task 11) |
| `restore --snapshot <id\|latest> --confirm <tag>` | `RestoreUseCase` (Task 11) |
| `audit`, `disk-budget` | `AuditUseCase`, `DiskBudgetUseCase` (Task 12) |
| `release --tag --commit --registry --repo-dir --source-url` | `ReleaseUseCase` (Task 9) — the CI job of Task 20 |

**Files:**
- Create: `v2/deploy/ops/src/composition/config.ts`, `v2/deploy/ops/src/composition/cli.ts`
- Test: `v2/deploy/ops/test/unit/cli.spec.ts`, `v2/deploy/ops/test/unit/layering.spec.ts`

**Interfaces:**
- Consumes: every use case of Tasks 7–12 and every adapter of Tasks 13–16; plan 01a — `RealSleeper`, `SystemClock`, `err`, `HOST_JOBS`, `HostJobStatus`.
- Produces (`config.ts`): `HOST_PATHS` (R5), `OpsEnvSchema`, `type OpsEnv`, `BackupEnvSchema`, `type BackupEnv`, `parseKeyValues(text)`, `parseConfig(schema, text | null, file)`.
- Produces (`cli.ts`): `USAGE`, `formatStatus(state, jobs): string`, `main(argv): Promise<number>` (0 ok, 1 failed, 2 usage); bin `jeeta-ops` = `dist/composition/cli.js`.

- [ ] **Step 1: Write the failing tests**

`v2/deploy/ops/test/unit/cli.spec.ts`:

```ts
import { formatStatus, main, USAGE } from '../../src/composition/cli';
import { BackupEnvSchema, OpsEnvSchema, parseConfig, parseKeyValues } from '../../src/composition/config';
import { finishedStatus, startedStatus } from '../../src/domain/host-job';
import { EMPTY_STATE, promote } from '../../src/domain/ops-state';
import { d } from './fixtures';

describe('jeeta-ops command line', () => {
  it('prints the usage and exits 2 on an unknown command or a missing argument', async () => {
    const err = jest.spyOn(process.stderr, 'write').mockImplementation(() => true);
    try {
      expect(await main([])).toBe(2);
      expect(await main(['update'])).toBe(2);
      expect(await main(['release', '--tag', 'jeeta2-0.1.0'])).toBe(2);
      expect(err).toHaveBeenLastCalledWith(`${USAGE}\n`);
    } finally {
      err.mockRestore();
    }
  });
  it('status shows both releases and every host job, failures by code', () => {
    const state = promote(promote(EMPTY_STATE, { tag: 'jeeta2-0.1.0', bundleDigest: d('a'), installedAt: '2026-10-01T08:00:00.000Z', phoneRelease: null }),
      { tag: 'jeeta2-0.2.0', bundleDigest: d('b'), installedAt: '2026-10-03T08:00:00.000Z', phoneRelease: 'jeeta2-0.2.0' });
    const ok = finishedStatus(startedStatus(null, 'backup-physical', '2026-10-03T07:05:00.000Z'), 'backup-physical', '2026-10-03T07:06:00.000Z', { ok: true });
    const failed = finishedStatus(startedStatus(null, 'backup-offsite', '2026-10-03T07:20:00.000Z'), 'backup-offsite', '2026-10-03T07:21:00.000Z', { ok: false, code: 'RESTIC_FAILED' });
    const text = formatStatus(state, [ok, null, failed]);
    expect(text.split('\n').slice(0, 5)).toEqual([
      'current   jeeta2-0.2.0 (installed 2026-10-03T08:00:00.000Z, phone jeeta2-0.2.0)',
      'previous  jeeta2-0.1.0 (installed 2026-10-01T08:00:00.000Z)',
      'backup-physical      ok 2026-10-03T07:06:00.000Z',
      'backup-logical       never run',
      'backup-offsite       FAILED RESTIC_FAILED at 2026-10-03T07:21:00.000Z',
    ]);
    expect(text.split('\n')).toHaveLength(2 + 12);
  });
});

describe('configuration files (R5): KEY=value, errors name keys and never values', () => {
  it('parses ops.env and refuses an upper-case registry without echoing it', () => {
    expect(parseConfig(OpsEnvSchema, '# ops\nJEETA_REGISTRY=ghcr.io/acme\nJEETA_REPOSITORY=acme/kds\n', 'ops.env')).toEqual({ JEETA_REGISTRY: 'ghcr.io/acme', JEETA_REPOSITORY: 'acme/kds' });
    expect(() => parseConfig(OpsEnvSchema, 'JEETA_REGISTRY=ghcr.io/SecretLookingValue\nJEETA_REPOSITORY=acme/kds\n', 'ops.env')).toThrow(/^ops\.env: JEETA_REGISTRY /);
    try {
      parseConfig(OpsEnvSchema, 'JEETA_REGISTRY=ghcr.io/SecretLookingValue\n', 'ops.env');
    } catch (e) {
      expect(String(e)).not.toContain('SecretLookingValue');
    }
    expect(() => parseConfig(OpsEnvSchema, null, '/etc/jeeta/ops/ops.env')).toThrow('/etc/jeeta/ops/ops.env is missing (runbook machine-setup.md)');
    expect(() => parseKeyValues('not a line')).toThrow('a line of the configuration file is not KEY=value');
  });
  it('wants the erasure log in its own repository and an age recipient', () => {
    const base = { RESTIC_REPOSITORY: 's3:https://s3.example.com/bucket/data', RESTIC_ERASURE_REPOSITORY: 's3:https://s3.example.com/bucket/erasure', JEETA_BACKUP_AGE_RECIPIENT: 'age1' + 'q'.repeat(58) };
    expect(BackupEnvSchema.safeParse(base).success).toBe(true);
    expect(BackupEnvSchema.safeParse({ ...base, RESTIC_ERASURE_REPOSITORY: base.RESTIC_REPOSITORY }).success).toBe(false);
    expect(BackupEnvSchema.safeParse({ ...base, JEETA_BACKUP_AGE_RECIPIENT: 'ssh-ed25519 AAAA' }).success).toBe(false);
  });
});
```

`v2/deploy/ops/test/unit/layering.spec.ts`:

```ts
// The hexagonal rule of spec §6.1 for the host tool (R10): domain and application import only their own layers,
// @jeeta/kernel, the @jeeta/contracts root entry and zod; domain never imports application; node:child_process lives
// only in src/adapters/process.ts; process.env is read only in composition/ and by that runner.
import { readdirSync, readFileSync, statSync } from 'node:fs';
import path from 'node:path';

interface Source { file: string; text: string }
const SRC = path.join(__dirname, '..', '..', 'src');
const walk = (dir: string): string[] => readdirSync(dir).flatMap((n) => {
  const p = path.join(dir, n);
  return statSync(p).isDirectory() ? walk(p) : p.endsWith('.ts') && !p.endsWith('.spec.ts') ? [p] : [];
});
const importsOf = (text: string): string[] =>
  [...text.matchAll(/(?:from\s+|import\s*\(\s*|require\s*\(\s*)['"]([^'"]+)['"]/g)].map((m) => m[1] ?? '');

export function layeringViolations(sources: readonly Source[]): string[] {
  const out: string[] = [];
  for (const { file, text } of sources) {
    const layer = file.split('/')[0];
    for (const spec of importsOf(text)) {
      if ((layer === 'domain' || layer === 'application') && !spec.startsWith('.') && !['@jeeta/kernel', '@jeeta/contracts', 'zod'].includes(spec)) out.push(`${file}: imports ${spec}`);
      if (layer === 'domain' && spec.startsWith('.') && spec.includes('application')) out.push(`${file}: domain imports ${spec}`);
      if (/^(node:)?child_process$/.test(spec) && file !== 'adapters/process.ts') out.push(`${file}: imports ${spec}`);
    }
    if (/process\.env\b/.test(text) && layer !== 'composition' && file !== 'adapters/process.ts') out.push(`${file}: reads process.env`);
  }
  return out;
}

describe('layering of @jeeta/ops', () => {
  it('catches each kind of violation on planted sources', () => {
    expect(layeringViolations([
      { file: 'domain/a.ts', text: "import { x } from '../application/ports';\nimport { readFileSync } from 'node:fs';" },
      { file: 'application/b.ts', text: "const cp = require('child_process');" },
      { file: 'adapters/docker.ts', text: "import { spawn } from 'node:child_process';\nconst h = process.env['HOME'];" },
      { file: 'composition/cli.ts', text: "import { spawn } from 'node:child_process';" },
    ])).toEqual([
      'domain/a.ts: domain imports ../application/ports',
      'domain/a.ts: imports node:fs',
      'application/b.ts: imports child_process', // not an allowed core import …
      'application/b.ts: imports child_process', // … and child_process outside the runner
      'adapters/docker.ts: imports node:child_process',
      'adapters/docker.ts: reads process.env',
      'composition/cli.ts: imports node:child_process',
    ]);
  });
  it('holds for the real sources', () => {
    const sources = walk(SRC).map((f) => ({ file: path.relative(SRC, f).split(path.sep).join('/'), text: readFileSync(f, 'utf8') }));
    expect(sources.length).toBeGreaterThan(20);
    expect(layeringViolations(sources)).toEqual([]);
  });
});
```

- [ ] **Step 2: Run them and see them fail**

Run: `pnpm --filter @jeeta/ops exec jest --config jest.config.cjs test/unit/cli.spec.ts test/unit/layering.spec.ts`
Expected: FAIL — `Cannot find module '../../src/composition/cli' from 'test/unit/cli.spec.ts'`; the layering suite passes already (it reads the sources that exist), which is fine: it guards every later change.

- [ ] **Step 3: Implement**

`v2/deploy/ops/src/composition/config.ts`:

```ts
// v2/deploy/ops/src/composition/config.ts — the host layout (R5) and the two configuration files of the ops tool. Neither
// file holds a secret: secrets are 0400 files (domain/secrets.ts); the repository URLs and the age recipient are not.
import { z } from 'zod';
import { GHCR_REGISTRY_RE, REPOSITORY_RE } from '../domain/release';
import { AGE_RECIPIENT_RE } from '../domain/secrets';

export const HOST_PATHS = {
  etc: '/etc/jeeta',
  envDir: '/etc/jeeta/env',
  opsEnv: '/etc/jeeta/ops/ops.env',
  backupEnv: '/etc/jeeta/backup/backup.env',
  backupCredentials: '/etc/jeeta/backup',
  natsKeys: '/etc/jeeta/nats/keys',
  natsConf: '/etc/jeeta/nats/nats.conf',
  phoneEnv: '/etc/jeeta/phone/phone.env',
  conversationDatabaseUrl: '/etc/jeeta/secrets/conversation/database_url',
  releases: '/opt/jeeta/releases',
  current: '/opt/jeeta/current',
  opsWork: '/var/lib/jeeta/ops',
  opsState: '/var/lib/jeeta/ops/state.json',
  sigstoreCache: '/var/lib/jeeta/ops/sigstore',
  jobs: '/var/lib/jeeta/jobs',
  staging: '/var/lib/jeeta/backup/staging',
  drillWork: '/var/lib/jeeta/backup/drill',
  preRestore: '/var/lib/jeeta/backup/pre-restore',
  resticCache: '/var/lib/jeeta/backup/restic-cache',
  erasureLog: '/var/lib/jeeta/conversation/erasure-log.jsonl',
} as const;

/** /etc/jeeta/ops/ops.env (root, 0644): where releases come from. */
export const OpsEnvSchema = z.object({
  /** ghcr.io/<owner>, lower case. */
  JEETA_REGISTRY: z.string().regex(GHCR_REGISTRY_RE),
  /** <owner>/<repo> whose .github/workflows/v2-ci.yml signs the images (R3). */
  JEETA_REPOSITORY: z.string().regex(REPOSITORY_RE),
});
export type OpsEnv = z.infer<typeof OpsEnvSchema>;

/** /etc/jeeta/backup/backup.env (root, 0600): the off-site repositories and the owner's offline age recipient. */
export const BackupEnvSchema = z.object({
  RESTIC_REPOSITORY: z.string().regex(/^(s3:https:\/\/\S+|\/\S+)$/),
  RESTIC_ERASURE_REPOSITORY: z.string().regex(/^(s3:https:\/\/\S+|\/\S+)$/),
  JEETA_BACKUP_AGE_RECIPIENT: z.string().regex(AGE_RECIPIENT_RE),
}).refine((e) => e.RESTIC_REPOSITORY !== e.RESTIC_ERASURE_REPOSITORY, { message: 'the erasure log needs its own repository (spec §10.4)' });
export type BackupEnv = z.infer<typeof BackupEnvSchema>;

/** KEY=value lines (no quotes, no interpolation); `#` comments and blank lines ignored. */
export function parseKeyValues(text: string): Record<string, string> {
  const out: Record<string, string> = {};
  for (const raw of text.split(/\r?\n/)) {
    const line = raw.trim();
    if (line === '' || line.startsWith('#')) continue;
    const eq = line.indexOf('=');
    if (eq <= 0) throw new Error('a line of the configuration file is not KEY=value');
    out[line.slice(0, eq)] = line.slice(eq + 1);
  }
  return out;
}

/** Parses one configuration file; the error names keys, never values. */
export function parseConfig<S extends z.ZodType>(schema: S, text: string | null, file: string): z.infer<S> {
  if (text === null) throw new Error(`${file} is missing (runbook machine-setup.md)`);
  const parsed = schema.safeParse(parseKeyValues(text));
  if (!parsed.success) throw new Error(`${file}: ${parsed.error.issues.map((i) => `${i.path.join('.') || 'file'} ${i.message}`).join('; ')}`);
  return parsed.data;
}
```

`v2/deploy/ops/src/composition/cli.ts`:

```ts
#!/usr/bin/env node
// v2/deploy/ops/src/composition/cli.ts — `jeeta-ops`, the composition root of the host tool: the only place that reads
// the process environment, the configuration files and the command line, and binds ports to adapters.
import { err, RealSleeper, SystemClock } from '@jeeta/kernel';
import { HOST_JOBS, type HostJobStatus } from '@jeeta/contracts';
import { BackupUseCases } from '../application/backup.use-case';
import { DrillUseCase } from '../application/drill.use-case';
import { FetchReleaseUseCase } from '../application/fetch-release.use-case';
import { AuditUseCase, DiskBudgetUseCase, EnvUseCase } from '../application/host-checks.use-case';
import { opsError, type Logger, type OpsResult, type Restic } from '../application/ports';
import { ReleaseUseCase } from '../application/release.use-case';
import { RestoreUseCase } from '../application/restore.use-case';
import { SecretsUseCase } from '../application/secrets.use-case';
import { UpdateUseCase } from '../application/update.use-case';
import type { OpsState } from '../domain/ops-state';
import { digestRef } from '../domain/release';
import type { SecretScope } from '../domain/secrets';
import { BuildxBuilder, GitCli } from '../adapters/buildx';
import { DockerClusterDb, DockerCompose, DockerImages, DockerNats } from '../adapters/docker';
import { DirHostJobStore, DiskReleaseStore, NodeFileSystem, NodeRandom } from '../adapters/host-files';
import { CliHostProbe, HttpMonitorClient, SystemdPhoneHost, TarAgePackager } from '../adapters/host-tools';
import { DockerDrillSandbox, DockerPgDataVolume } from '../adapters/postgres-volumes';
import { NodeProcessRunner } from '../adapters/process';
import { DockerRestic } from '../adapters/restic';
import { COSIGN_UID } from '../adapters/images';
import { CosignSigner, CosignVerifier } from '../adapters/signing';
import { BackupEnvSchema, HOST_PATHS, OpsEnvSchema, parseConfig } from './config';

/** Before /etc/jeeta/backup/backup.env exists the physical and logical jobs still stage locally; anything off-site fails. */
const notConfigured = (): Promise<OpsResult<never>> => Promise.resolve(err(opsError('NOT_CONFIGURED', '/etc/jeeta/backup/backup.env is missing')));
const NOT_CONFIGURED_RESTIC: Restic = { init: notConfigured, backupFile: notConfigured, latest: notConfigured, forget: notConfigured, dump: notConfigured, check: notConfigured };

export const USAGE = `usage: jeeta-ops <command>
  status                                     the installed releases and the last run of every host job
  fetch <jeeta2-tag>                         verify every signature of a release and pull it (changes nothing else)
  update <jeeta2-tag> [--first-install] [--rehearse-rollback]
  secrets init [--release <jeeta2-tag>] | check | put <id>    (put reads the value from standard input)
  env init | check [--release <jeeta2-tag>]                  (--release: before the first install; default: current)
  backup init | physical | logical | offsite | erasure-log
  drill
  restore --snapshot <id|latest> --confirm <active jeeta2-tag>
  audit
  disk-budget
  release --tag <jeeta2-tag> --commit <sha> --registry ghcr.io/<owner> --repo-dir <checkout> --source-url https://github.com/<owner>/<repo>
                                             (the CI release job)`;

/** `jeeta-ops status`: one line per installed release and per host job (contracts §9.4), for the daily check. */
export function formatStatus(state: OpsState, jobs: ReadonlyArray<HostJobStatus | null>): string {
  const rel = (label: string, r: OpsState['current']): string =>
    `${label.padEnd(9)} ${r === null ? '—' : `${r.tag} (installed ${r.installedAt}${r.phoneRelease === null ? '' : `, phone ${r.phoneRelease}`})`}`;
  const lines = [rel('current', state.current), rel('previous', state.previous)];
  if (state.pending !== undefined) {
    lines.push(`pending   the update to ${state.pending.tag} stopped half-way: the next sudo /opt/jeeta/bin/update.sh rolls it back first`);
  }
  HOST_JOBS.forEach((job, i) => {
    const s = jobs[i] ?? null;
    const last = s === null ? 'never run' : s.lastErrorCode !== null ? `FAILED ${s.lastErrorCode} at ${s.lastFinishAt ?? '?'}` : `ok ${s.lastOkAt ?? s.lastStartAt ?? '?'}`;
    lines.push(`${job.padEnd(20)} ${last}`);
  });
  return lines.join('\n');
}

const logger: Logger = {
  info: (msg, fields) => process.stdout.write(`${JSON.stringify({ level: 'info', msg, ...fields })}\n`),
  warn: (msg, fields) => process.stderr.write(`${JSON.stringify({ level: 'warn', msg, ...fields })}\n`),
  error: (msg, fields) => process.stderr.write(`${JSON.stringify({ level: 'error', msg, ...fields })}\n`),
};
const flag = (args: readonly string[], name: string): string | null => {
  const i = args.indexOf(name);
  return i >= 0 ? (args[i + 1] ?? null) : null;
};
const report = <T>(r: OpsResult<T>, print: (v: T) => string): number => {
  if (r.ok) { process.stdout.write(`${print(r.value)}\n`); return 0; }
  process.stderr.write(`${r.error.code}: ${r.error.message}\n`);
  return 1;
};
async function readStdin(): Promise<string> {
  const chunks: Buffer[] = [];
  for await (const c of process.stdin) chunks.push(c as Buffer);
  return Buffer.concat(chunks).toString('utf8');
}

export async function main(argv: readonly string[]): Promise<number> {
  const [command, sub, ...rest] = argv;
  const run = new NodeProcessRunner();
  const clock = new SystemClock();
  const sleeper = new RealSleeper();
  const files = new NodeFileSystem();
  const releases = new DiskReleaseStore(files, { releases: HOST_PATHS.releases, current: HOST_PATHS.current, state: HOST_PATHS.opsState, envDir: HOST_PATHS.envDir, phoneEnv: HOST_PATHS.phoneEnv });
  const jobs = new DirHostJobStore(files, HOST_PATHS.jobs);
  const dockerPaths = { etc: HOST_PATHS.etc, natsKeys: HOST_PATHS.natsKeys, natsConf: HOST_PATHS.natsConf, work: HOST_PATHS.opsWork };
  const compose = new DockerCompose(run, releases, dockerPaths);
  const db = new DockerClusterDb(run, compose, releases);
  const nats = new DockerNats(run, dockerPaths, (text) => files.writeAtomic(HOST_PATHS.natsConf, text, { mode: 0o644, uid: 0, gid: 0 }));
  const images = new DockerImages(run);
  const phone = new SystemdPhoneHost(run, db);
  const loadOps = async () => parseConfig(OpsEnvSchema, await files.readText(HOST_PATHS.opsEnv), HOST_PATHS.opsEnv);
  const loadBackup = async () => parseConfig(BackupEnvSchema, await files.readText(HOST_PATHS.backupEnv), HOST_PATHS.backupEnv);
  const secrets = new SecretsUseCase({ files, random: new NodeRandom(), natsKeys: nats, clock, logger });
  const scopes = async (): Promise<SecretScope[]> => ((await phone.installed()) ? ['stack', 'phone'] : ['stack']);
  const verifierFor = async () => {
    // cosign runs as its image's user (65532): its TUF cache must be that user's, and nobody else's.
    await files.ensureDir(HOST_PATHS.sigstoreCache, { mode: 0o700, uid: COSIGN_UID, gid: COSIGN_UID });
    return new CosignVerifier(run, { kind: 'keyless', repository: (await loadOps()).JEETA_REPOSITORY }, HOST_PATHS.sigstoreCache);
  };
  const restic = async () => {
    const b = await loadBackup();
    return new DockerRestic(run, { repositories: { data: b.RESTIC_REPOSITORY, erasure: b.RESTIC_ERASURE_REPOSITORY }, credentialsDir: HOST_PATHS.backupCredentials, cacheDir: HOST_PATHS.resticCache });
  };
  const provisionImage = async (tag: string | null): Promise<string | null> => {
    const t = tag ?? (await releases.readState()).current?.tag ?? null;
    if (t === null) return null;
    const m = await releases.readManifest(t);
    return m.ok ? digestRef(m.value.registry, 'nats-provision', m.value.images['nats-provision']) : null;
  };

  switch (command) {
    case 'status': {
      const jobsRead = await Promise.all(HOST_JOBS.map((j) => jobs.read(j)));
      process.stdout.write(`${formatStatus(await releases.readState(), jobsRead)}\n`);
      return 0;
    }
    case 'fetch': {
      if (sub === undefined) break;
      const ops = await loadOps();
      const r = await new FetchReleaseUseCase({ verifier: await verifierFor(), images, releases, registry: ops.JEETA_REGISTRY }).execute(sub, { pullPhone: await phone.installed() });
      return report(r, (v) => `fetched ${v.manifest.tag} (commit ${v.manifest.commit}); every signature verified`);
    }
    case 'update': {
      if (sub === undefined) break;
      const ops = await loadOps();
      const uc = new UpdateUseCase({
        verifier: await verifierFor(), images, compose, db, phone, monitor: new HttpMonitorClient(), jobs, releases, nats, files, clock, sleeper, logger,
        registry: ops.JEETA_REGISTRY, secretProblems: async () => secrets.check(await scopes()),
      });
      const r = await uc.execute({ tag: sub, firstInstall: rest.includes('--first-install'), rehearseRollback: rest.includes('--rehearse-rollback') });
      return report(r, (v) => `${v.outcome} ${v.tag}; restarted: ${v.restarted.join(', ') || 'none'}; applied: ${JSON.stringify(v.applied)}`);
    }
    case 'secrets': {
      if (sub === 'init') {
        const image = await provisionImage(flag(rest, '--release'));
        if (image === null) { process.stderr.write('secrets init needs --release <tag> before the first install\n'); return 2; }
        return report(await secrets.init(image, await scopes()), (v) => `created: ${v.created.join(', ') || 'none'}\nstill to put (jeeta-ops secrets put <id>): ${v.toPut.join(', ') || 'none'}`);
      }
      if (sub === 'check') {
        const problems = await secrets.check([...(await scopes()), ...((await files.readText(HOST_PATHS.backupEnv)) === null ? [] : ['backup' as const])]);
        process.stdout.write(problems.length === 0 ? 'secrets OK\n' : `${problems.join('\n')}\n`);
        return problems.length === 0 ? 0 : 1;
      }
      if (sub === 'put' && rest[0] !== undefined) return report(await secrets.put(rest[0], await readStdin()), () => `stored ${rest[0]}`);
      break;
    }
    case 'env': {
      const tag = flag(rest, '--release') ?? (await releases.readState()).current?.tag ?? null;
      if (tag === null || (sub !== 'init' && sub !== 'check')) break;
      const env = new EnvUseCase({ releases, files, envDir: HOST_PATHS.envDir });
      if (sub === 'init') { process.stdout.write(`created: ${(await env.init(tag)).join(', ') || 'none'}\n`); return 0; }
      const drifts = (await env.check(tag)).filter((d) => d.missing.length + d.unknown.length + d.duplicated.length + d.secretLooking.length > 0);
      for (const d of drifts) process.stdout.write(`${d.file}: missing [${d.missing.join(', ')}] unknown [${d.unknown.join(', ')}] duplicated [${d.duplicated.join(', ')}] secret-looking [${d.secretLooking.join(', ')}]\n`);
      return drifts.some((d) => d.missing.length + d.duplicated.length + d.secretLooking.length > 0) ? 1 : 0;
    }
    case 'backup': {
      const b = await loadBackup().catch(() => null);
      if (sub === 'init') {
        const r = await restic();
        for (const repo of ['data', 'erasure'] as const) {
          const made = await r.init(repo);
          if (!made.ok) return report(made, () => '');
          process.stdout.write(`${repo} repository: ${made.value}\n`);
        }
        return 0;
      }
      const uc = new BackupUseCases({
        db, files, restic: b === null ? NOT_CONFIGURED_RESTIC : await restic(), packager: new TarAgePackager(run), jobs, releases, clock, logger,
        paths: { staging: HOST_PATHS.staging, erasureLog: HOST_PATHS.erasureLog }, ageRecipient: b?.JEETA_BACKUP_AGE_RECIPIENT ?? null,
      });
      const job = sub === 'physical' ? uc.physical() : sub === 'logical' ? uc.logical() : sub === 'offsite' ? uc.offsite() : sub === 'erasure-log' ? uc.erasureLogShip() : null;
      if (job === null) break;
      const outcome = await job;
      process.stdout.write(`${JSON.stringify(outcome)}\n`);
      return outcome.ok ? 0 : 1;
    }
    case 'drill': {
      // Without backup.env the drill still writes its status file (NOT_CONFIGURED), so the monitor sees why it did not run.
      const configured = (await files.readText(HOST_PATHS.backupEnv)) !== null;
      const outcome = await new DrillUseCase({
        restic: configured ? await restic() : NOT_CONFIGURED_RESTIC, files, jobs, releases, clock, logger,
        sandbox: new DockerDrillSandbox({ run, clock, sleeper, workDir: HOST_PATHS.drillWork, provisionImage: () => provisionImage(null), restoreHoldUid: 10140 }),
        paths: { work: HOST_PATHS.drillWork, conversationDatabaseUrl: HOST_PATHS.conversationDatabaseUrl, erasureLog: HOST_PATHS.erasureLog },
      }).execute();
      process.stdout.write(`${JSON.stringify(outcome)}\n`);
      return outcome.ok ? 0 : 1;
    }
    case 'restore': {
      const snapshot = flag([sub ?? '', ...rest], '--snapshot');
      const confirm = flag([sub ?? '', ...rest], '--confirm');
      if (snapshot === null || confirm === null) break;
      const r = await new RestoreUseCase({
        restic: await restic(), compose, pgData: new DockerPgDataVolume(run), phone, files, releases, clock, logger,
        paths: { work: HOST_PATHS.drillWork, preRestore: HOST_PATHS.preRestore, erasureLog: HOST_PATHS.erasureLog }, conversationUid: 10140,
      }).execute({ snapshot, confirm });
      return report(r, (v) => [`restored ${v.snapshot}; the previous data directory is in ${v.savedTo}`, ...v.next].join('\n'));
    }
    case 'audit': {
      const findings = await new AuditUseCase({ probe: new CliHostProbe(run), secretProblems: async () => secrets.check(await scopes()) }).execute();
      for (const f of findings) process.stdout.write(`${f.state.toUpperCase().padEnd(7)} ${f.id.padEnd(4)} ${f.title} — ${f.detail}\n`);
      return findings.every((f) => f.state === 'pass') ? 0 : 1;
    }
    case 'disk-budget': {
      const r = await new DiskBudgetUseCase({ probe: new CliHostProbe(run), files }).execute();
      process.stdout.write(`${r.text}\n`);
      return r.over ? 1 : 0;
    }
    case 'release': {
      const args = [sub ?? '', ...rest];
      const tag = flag(args, '--tag');
      const commit = flag(args, '--commit');
      const registry = flag(args, '--registry');
      const repoDir = flag(args, '--repo-dir');
      const sourceUrl = flag(args, '--source-url');
      if (tag === null || commit === null || registry === null || repoDir === null || sourceUrl === null) break;
      // The label links each GHCR package to the public repository (its page then shows the source).
      const builder = new BuildxBuilder(run, `${repoDir}/v2`, ['--label', `org.opencontainers.image.source=${sourceUrl}`]);
      const r = await new ReleaseUseCase({
        builder, signer: new CosignSigner(run, { kind: 'keyless' }), git: new GitCli(run, repoDir), files, clock, logger,
        manifestPath: `${repoDir}/v2/deploy/bundle/release.json`,
      }).execute({ tag, commit, registry });
      return report(r, (v) => `released ${v.manifest.tag}: bundle ${v.bundleDigest}, ${Object.keys(v.manifest.images).length} images signed`);
    }
    default:
      break;
  }
  process.stderr.write(`${USAGE}\n`);
  return 2;
}

if (require.main === module) {
  void main(process.argv.slice(2)).then(
    (code) => process.exit(code),
    (e: unknown) => { process.stderr.write(`jeeta-ops FAILED: ${e instanceof Error ? e.message : 'unknown error'}\n`); process.exit(1); },
  );
}
```

- [ ] **Step 4: Run them and see them pass**

Run: `pnpm --filter @jeeta/ops test && pnpm build && node deploy/ops/dist/composition/cli.js; echo "exit=$?"; pnpm typecheck && pnpm lint && pnpm arch`
Expected: `Tests: 144 passed, 144 total` (23 suites: the 16 of Tasks 1–12 with 113, process 4, host-files 6, docker 9, buildx 2, host-tools 4, cli 4, layering 2); the CLI prints the usage (first line `usage: jeeta-ops <command>`) on stderr and `exit=2`; type-check, lint and the dependency rules silent.

- [ ] **Step 5: Commit**

```bash
cd ..
git add v2/deploy/ops/src/composition v2/deploy/ops/test/unit/cli.spec.ts v2/deploy/ops/test/unit/layering.spec.ts
git commit -m "feat(v2-ops): jeeta-ops composition root, host layout and configuration files, and the layering rule"
cd v2
```

---

### Task 18: The deploy bundle image and the phone image

Spec §12.1 ("`phone` servisinin tek derleme hattı vardır: CI imajı üretir; makinedeki güncelleme betiği uygulamayı
imajdan çıkarıp birimi yeniden başlatır"), §12.5; contracts §9.6 with R1, R2, R11, §11 b.10 (the proven Dockerfile
shape: node image by digest, optional `extra_ca` build secret, whole workspace installed frozen, `pnpm deploy`). Both
images are `FROM scratch` and never run: the bundle carries `release.json`, the deploy files and the two host tools
(`@jeeta/ops`, and plan 07's `@jeeta/jeeta-cli` = `jeeta stop-all`); the phone image carries a release directory that
plan 05's host layout runs. `release.json` is written by the release job into `deploy/bundle/` and never committed.

**Files:**
- Create: `v2/deploy/bundle/Dockerfile`, `v2/services/phone/Dockerfile`
- Modify: `v2/.gitignore`
- Test: `v2/deploy/ops/test/ops/images.ops.spec.ts` (lane `ops`)

**Interfaces:**
- Consumes: Tasks 1, 13, 15, 17 — `ReleaseManifestSchema`, `DockerImages.extract`, `RecordingRunner`, `sampleManifest`, the CLI's usage; plan 05 — `@jeeta/phone` (`prisma` a runtime dependency, scripts `prisma:generate`, `files: [dist, prisma, prisma.config.ts]`, `services/phone/tsconfig.build.json`); plan 07 — `@jeeta/jeeta-cli` (`deploy/jeeta`, `dist/cli.js`); plans 02, 04, 05 — `deploy/env/{auth,auth-migrate,gateway,phone}.env.example`; plan 01b — `deploy/compose`, `deploy/postgres`.
- Produces: image `jeeta-v2-deploy` target `bundle` (`/bundle/{release.json,deploy,docs,tools/ops,tools/jeeta}`), image `jeeta-v2-phone` target `release` (`/app` = the phone release).

- [ ] **Step 1: Write the failing test**

`v2/deploy/ops/test/ops/images.ops.spec.ts`:

```ts
// The two images this plan adds, built from the real workspace (R1, R11): the deploy bundle carries release.json, the
// compose file, every env template, the bootstrap SQL, the host install and units, the runbooks and the two host tools
// (which run on the pinned Node); the phone image carries a release update.sh can unpack and migrate on the host.
// Slow (each build installs the whole workspace): this lane's timeout is 30 minutes.
import { execFileSync, spawnSync } from 'node:child_process';
import { existsSync, mkdtempSync, readdirSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { randomBytes } from 'node:crypto';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { docker, requireDocker } from '@jeeta/test-kit';
import { DockerImages } from '../../src/adapters/docker';
import { ReleaseManifestSchema } from '../../src/domain/release';
import { sampleManifest } from '../unit/fixtures';
import { RecordingRunner } from './support/recording-runner';

const V2 = path.join(__dirname, '..', '..', '..', '..');
const id = randomBytes(4).toString('hex');
const root = mkdtempSync(path.join(tmpdir(), 'jeeta-ops-images-'));
const MANIFEST = path.join(V2, 'deploy', 'bundle', 'release.json');
const BUNDLE_TAG = `jeeta-v2-ops-test/deploy:${id}`;
const PHONE_TAG = `jeeta-v2-ops-test/phone:${id}`;
const secret = process.env['NODE_EXTRA_CA_CERTS'] === undefined ? [] : ['--secret', `id=extra_ca,src=${process.env['NODE_EXTRA_CA_CERTS']}`];
const build = (dockerfile: string, target: string, tag: string): void => {
  execFileSync('docker', ['build', '-q', ...secret, '-f', dockerfile, '--target', target, '-t', tag, '.'], { cwd: V2, stdio: 'pipe', timeout: 1_500_000 });
};

beforeAll(async () => { await requireDocker(); });
afterAll(async () => {
  rmSync(MANIFEST, { force: true });
  await docker(['image', 'rm', '-f', BUNDLE_TAG, PHONE_TAG]).catch(() => '');
  rmSync(root, { recursive: true, force: true });
});

describe('deploy bundle image (R1)', () => {
  it('holds release.json, the deploy files, the runbooks and two host tools that run', async () => {
    writeFileSync(MANIFEST, JSON.stringify(sampleManifest({ tag: 'jeeta2-0.0.1' })));
    build('deploy/bundle/Dockerfile', 'bundle', BUNDLE_TAG);
    const out = path.join(root, 'bundle');
    expect(await new DockerImages(new RecordingRunner()).extract(BUNDLE_TAG, '/bundle', out)).toEqual({ ok: true, value: undefined });
    expect(ReleaseManifestSchema.parse(JSON.parse(execFileSync('cat', [path.join(out, 'release.json')], { encoding: 'utf8' }))).tag).toBe('jeeta2-0.0.1');
    for (const f of ['deploy/compose/compose.yaml', 'deploy/postgres/init/010-conversation.sql', 'deploy/host/host-files.txt', 'deploy/systemd/jeeta-restore-drill.timer',
      'docs/runbooks/release-and-update.md', 'docs/security/internet-facing-path.md', 'tools/ops/dist/composition/cli.js', 'tools/jeeta/dist/cli.js']) {
      expect(existsSync(path.join(out, f))).toBe(true);
    }
    expect(readdirSync(path.join(out, 'deploy', 'env'))).toEqual(expect.arrayContaining(['auth.env.example', 'auth-migrate.env.example', 'mail.env.example', 'monitor.env.example', 'gateway.env.example', 'phone.env.example']));
    expect(readdirSync(path.join(out, 'deploy', 'env')).some((f) => f.endsWith('.env'))).toBe(false);
    expect(statSync(path.join(out, 'deploy', 'host', 'install-host.sh')).mode & 0o111).not.toBe(0);
    const ops = spawnSync(process.execPath, [path.join(out, 'tools', 'ops', 'dist', 'composition', 'cli.js')], { encoding: 'utf8' });
    expect([ops.status, ops.stderr.split('\n')[0]]).toEqual([2, 'usage: jeeta-ops <command>']);
    const jeeta = spawnSync(process.execPath, [path.join(out, 'tools', 'jeeta', 'dist', 'cli.js')], { encoding: 'utf8' });
    expect([jeeta.status, jeeta.stderr.trim()]).toEqual([2, 'usage: jeeta stop-all --reason <text> [--nats-url nats://127.0.0.1:4222] [--seed-file /etc/jeeta/breakglass.nk]']);
  });
});

describe('phone image (R11)', () => {
  it('holds a release the host can migrate and run', async () => {
    build('services/phone/Dockerfile', 'release', PHONE_TAG);
    const out = path.join(root, 'phone');
    expect(await new DockerImages(new RecordingRunner()).extract(PHONE_TAG, '/app', out)).toEqual({ ok: true, value: undefined });
    for (const f of ['dist/composition/main.js', 'dist/composition/cli.js', 'prisma.config.ts', 'node_modules/.bin/prisma']) expect(existsSync(path.join(out, f))).toBe(true);
    expect(readdirSync(path.join(out, 'prisma', 'migrations')).filter((d) => /^\d{14}_/.test(d)).length).toBeGreaterThan(0);
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run: `pnpm --filter @jeeta/ops exec jest --config jest.ops.config.cjs test/ops/images.ops.spec.ts`
Expected: FAIL — `Command failed: docker build -q … -f deploy/bundle/Dockerfile …` with `ERROR: failed to build: resolve : lstat deploy/bundle: no such file or directory`.

- [ ] **Step 3: Write the Dockerfiles and keep `release.json` out of git**

`v2/deploy/bundle/Dockerfile`:

```dockerfile
# syntax=docker/dockerfile:1
# The signed deploy bundle (R1): FROM scratch, never run; update.sh verifies it by tag, then unpacks /bundle into
# /opt/jeeta/releases/<tag>/. Build from the v2 root after the release job wrote deploy/bundle/release.json (R2):
#   docker build -f deploy/bundle/Dockerfile --target bundle -t jeeta-v2-deploy:<tag> .
ARG NODE_IMAGE=node:24.21.0-bookworm-slim@sha256:0e0ff40c39bc087845bfb27465a0df4ea419520094bc35842ff83dd8cbe6f9b6

FROM ${NODE_IMAGE} AS build
ENV COREPACK_ENABLE_DOWNLOAD_PROMPT=0 CHECKPOINT_DISABLE=1
WORKDIR /w
# Optional build secret for networks behind a TLS-inspecting proxy (contracts §11 e.1):
#   docker build --secret id=extra_ca,src=/etc/ssl/certs/ca-certificates.crt ...
COPY . .
RUN --mount=type=secret,id=extra_ca,required=false \
    if [ -f /run/secrets/extra_ca ]; then export NODE_EXTRA_CA_CERTS=/run/secrets/extra_ca; fi \
 && test -f deploy/bundle/release.json \
 && corepack enable pnpm \
 && pnpm install --frozen-lockfile \
 && pnpm exec tsc -b deploy/ops/tsconfig.build.json deploy/jeeta/tsconfig.build.json \
 && pnpm --filter @jeeta/ops --prod deploy /out/tools/ops \
 && pnpm --filter @jeeta/jeeta-cli --prod deploy /out/tools/jeeta \
 && mkdir -p /out/deploy/env /out/docs \
 && cp -r deploy/compose deploy/postgres deploy/host deploy/systemd /out/deploy/ \
 && cp deploy/env/*.env.example /out/deploy/env/ \
 && cp -r docs/runbooks docs/security /out/docs/ \
 && cp deploy/bundle/release.json /out/release.json \
 && chmod -R u=rwX,go=rX /out

FROM scratch AS bundle
COPY --from=build /out /bundle
```

`v2/services/phone/Dockerfile`:

```dockerfile
# syntax=docker/dockerfile:1
# The phone service's build (R11; spec §12.1 "telefon servisinin tek derleme hattı vardır"): never run as a container.
# update.sh unpacks /app onto the host (/opt/jeeta-phone/releases/<tag>/), where systemd runs it as jeeta-phone.
#   docker build -f services/phone/Dockerfile --target release -t jeeta-v2-phone:<tag> .
ARG NODE_IMAGE=node:24.21.0-bookworm-slim@sha256:0e0ff40c39bc087845bfb27465a0df4ea419520094bc35842ff83dd8cbe6f9b6

FROM ${NODE_IMAGE} AS build
ENV COREPACK_ENABLE_DOWNLOAD_PROMPT=0 CHECKPOINT_DISABLE=1
# OpenSSL 3, so Prisma's postinstall picks the schema engine Ubuntu 24.04 runs (contracts §11 e.14; the phone's Prisma
# CLI is a runtime dependency: the host runs `jeeta-phone migrate up` from the release directory, plan 05)
RUN apt-get update && apt-get install -y --no-install-recommends openssl && rm -rf /var/lib/apt/lists/*
WORKDIR /w
COPY . .
RUN --mount=type=secret,id=extra_ca,required=false \
    if [ -f /run/secrets/extra_ca ]; then export NODE_EXTRA_CA_CERTS=/run/secrets/extra_ca; fi \
 && corepack enable pnpm \
 && pnpm install --frozen-lockfile \
 && pnpm --filter @jeeta/phone run prisma:generate \
 && pnpm exec tsc -b services/phone/tsconfig.build.json \
 && pnpm --filter @jeeta/phone --prod deploy /out \
 && test -f /out/dist/composition/main.js && test -f /out/dist/composition/cli.js \
 && test -d /out/prisma/migrations && test -x /out/node_modules/.bin/prisma \
 && chmod -R u=rwX,go=rX /out

FROM scratch AS release
COPY --from=build /out /app
```

Append to `v2/.gitignore`:

```text
# written by the release job before the deploy bundle is built (plan 10 R2); never committed
deploy/bundle/release.json
```

`v2/.dockerignore` needs no change: it keeps `deploy/bundle/release.json`, `docs/` and every `deploy/env/*.env.example`
in the build context and excludes the machine's `deploy/env/*.env` and the development stack's state (plan 01b).

- [ ] **Step 4: Run it and see it pass**

Run: `pnpm build && pnpm --filter @jeeta/ops exec jest --config jest.ops.config.cjs test/ops/images.ops.spec.ts && git status --short deploy/bundle`
Expected: `Tests: 2 passed, 2 total` (10–20 minutes: each build installs the workspace); `git status` prints only `?? deploy/bundle/Dockerfile` (the test removed `release.json`, and git ignores it anyway). Behind a TLS-inspecting proxy export `NODE_EXTRA_CA_CERTS` first: the test passes it to `docker build` as the `extra_ca` secret.

- [ ] **Step 5: Commit**

```bash
cd ..
git add v2/deploy/bundle/Dockerfile v2/services/phone/Dockerfile v2/.gitignore v2/deploy/ops/test/ops/images.ops.spec.ts
git commit -m "feat(v2-deploy): the signed deploy bundle image and the phone release image"
cd v2
```

---

### Task 19: The host install — Node, host tools, `update.sh`, the host jobs' units and timers, journald's cap

Spec §12.1 ("ana makinede sabit bir Node 24 sürümü vardır"), §12.5 (`update.sh` only when the operator runs it — no
timer), §12.6 (backups and the drill are supervised jobs with their own status files), §10.4 (the erasure log shipped on
every change), §9.7 (journald and container logs bounded); contracts §9.4 / R6 (writers and cadences), R5, R8. One
manifest (`deploy/host/host-files.txt`) drives both the install and the uninstall, so the uninstall removes exactly what
the install placed (the reversible-pair rule applied to the host); every removal names a literal path. The install takes
the bundle it lives in (`/opt/jeeta/releases/<tag>` after an update, or a freshly verified bundle on a new machine),
installs the pinned Node only after its SHA-256 matched, copies the host tools, and creates the directories the
containers and jobs own (uid 10140 for the conversation's erasure log, 10160 for the monitor's state, 65532 for cosign's
cache, `root:jeeta-jobs` 0775 for the status files). `update.sh` is a thin, locked wrapper around `jeeta-ops update`
that keeps a log and, after a successful update, installs the new release's host files. The operator runs it over SSH,
and a dropped session (SIGHUP, then a broken pipe on the terminal) would kill an update between its migrations and its
green — so the work runs in the transient unit `jeeta-update.service` (`systemd-run --wait --collect`, output appended
to the log file), and the operator's shell only follows the log and returns the unit's exit code (systemd-run
propagates it). A second `update.sh` while one runs is refused (the unit name is taken, and the inner run holds a
`flock`). What a power loss in the middle leaves behind is the `pending` record of Task 8, which the next run rolls back.

| Unit | Runs | Status file |
|---|---|---|
| `jeeta-backup-physical.{service,timer}` | `jeeta-ops backup physical`, hourly at `:05` | `backup-physical` |
| `jeeta-backup-offsite.{service,timer}` | `jeeta-ops backup offsite`, hourly at `:20` | `backup-offsite` |
| `jeeta-backup-logical.{service,timer}` | `jeeta-ops backup logical`, daily 02:35 | `backup-logical` |
| `jeeta-restore-drill.{service,timer}` | `jeeta-ops drill`, monthly (the 1st, 04:30) | `restore-drill` |
| `jeeta-erasure-log-ship.{service,path,timer}` | `jeeta-ops backup erasure-log`, on every change of the erasure log, plus a daily 03:50 backstop | `erasure-log-ship` |

**Files:**
- Create: `v2/deploy/host/install-host.sh`, `v2/deploy/host/uninstall-host.sh`, `v2/deploy/host/host-files.txt`, `v2/deploy/host/update.sh`, `v2/deploy/host/ops.env.example`, `v2/deploy/host/backup.env.example`, `v2/deploy/host/bin/jeeta-ops`, `v2/deploy/host/bin/jeeta`, `v2/deploy/host/journald/50-jeeta.conf`, `v2/deploy/host/docker/daemon.json`
- Create: `v2/deploy/systemd/jeeta-backup-physical.service`, `jeeta-backup-physical.timer`, `jeeta-backup-logical.service`, `jeeta-backup-logical.timer`, `jeeta-backup-offsite.service`, `jeeta-backup-offsite.timer`, `jeeta-restore-drill.service`, `jeeta-restore-drill.timer`, `jeeta-erasure-log-ship.service`, `jeeta-erasure-log-ship.path`, `jeeta-erasure-log-ship.timer` (all under `v2/deploy/systemd/`, next to plan 05's phone units)
- Test: `v2/deploy/ops/test/unit/host-install.spec.ts` (unit), `v2/deploy/ops/test/ops/install-host.ops.spec.ts` (lane `ops`)

**Interfaces:**
- Consumes: Task 17 — `USAGE` and the commands `status`, `update`, `backup physical|logical|offsite|erasure-log`, `drill`; Task 1 fixtures `sampleManifest`; plan 01a — `HOST_JOB_RULES`, `docker`, `labelArgs`, `requireDocker`; plan 07 — `deploy/jeeta/dist/cli.js` (`jeeta stop-all`).
- Produces: `sudo <bundle>/deploy/host/install-host.sh [--bundle <dir>] [--node-tarball <file>]` (last line `install-host: OK (node v24.21.0)`), `uninstall-host.sh [--purge]` (last line `uninstall-host: OK`), `/usr/local/sbin/jeeta-ops`, `/usr/local/sbin/jeeta`, `/opt/jeeta/bin/update.sh <tag> [--first-install] [--rehearse-rollback]` (exit 0 / 1 / 2; the work runs in the transient unit `jeeta-update.service`), the units and timers above.

- [ ] **Step 1: Write the failing tests**

`v2/deploy/ops/test/unit/host-install.spec.ts`:

```ts
// The host install's files (R5, R6, R8; spec §12.5, §12.6, §9.7): one manifest drives install and uninstall, every
// unit runs a real jeeta-ops command, the timers keep the cadences of contracts §9.4, nothing runs update.sh on a timer.
import { existsSync, readdirSync, readFileSync } from 'node:fs';
import path from 'node:path';
import { HOST_JOB_RULES } from '@jeeta/contracts';
import { USAGE } from '../../src/composition/cli';

const V2 = path.join(__dirname, '..', '..', '..', '..');
const read = (rel: string): string => readFileSync(path.join(V2, rel), 'utf8');
const manifest = read('deploy/host/host-files.txt').split('\n').filter((l) => l !== '' && !l.startsWith('#')).map((l) => l.split(' '));

describe('deploy/host (the host install)', () => {
  it('every manifest row names an existing source and a destination install-host owns', () => {
    expect(manifest).toHaveLength(15);
    for (const [mode, owner, src, dest] of manifest) {
      expect(mode).toMatch(/^0(644|755)$/);
      expect(owner).toBe('root:root');
      expect(existsSync(path.join(V2, src ?? ''))).toBe(true);
      expect(dest).toMatch(/^(\/etc\/systemd\/system\/jeeta-|\/etc\/systemd\/journald\.conf\.d\/50-jeeta\.conf$|\/usr\/local\/sbin\/jeeta|\/opt\/jeeta\/bin\/)/);
    }
  });
  it('install and uninstall walk the same manifest; the uninstall removes only literal, owned paths', () => {
    expect(read('deploy/host/install-host.sh')).toContain('done < "$BUNDLE/deploy/host/host-files.txt"');
    expect(read('deploy/host/uninstall-host.sh')).toContain('done < "$BUNDLE/deploy/host/host-files.txt"');
    for (const script of ['deploy/host/install-host.sh', 'deploy/host/uninstall-host.sh']) {
      for (const line of read(script).split('\n').filter((l) => /\brm -r?f\b/.test(l))) expect(line).not.toMatch(/rm -r?f (--\s+)?"?\$[A-Z]/);
    }
  });
  it('pins the host Node by SHA-256 and checks it before unpacking', () => {
    const s = read('deploy/host/install-host.sh');
    expect(s).toContain('readonly NODE_VERSION=24.21.0');
    expect(s).toContain('readonly NODE_SHA256=fd8e59d5a511510f6a298afb548f18c7d2b1be404d8b4a27d94fbe49f56cb2d6');
    expect(s.indexOf('sha256sum -c -')).toBeLessThan(s.indexOf('tar -xJf'));
  });
  it('every host-job unit runs a jeeta-ops command, and every timer keeps its job inside the monitor’s expectation', () => {
    const units = readdirSync(path.join(V2, 'deploy', 'systemd')).filter((f) => /^jeeta-(backup|restore|erasure)/.test(f));
    expect(units).toHaveLength(11);
    const commands = units.filter((u) => u.endsWith('.service')).map((u) => /ExecStart=\/usr\/local\/sbin\/jeeta-ops (.+)/.exec(read(`deploy/systemd/${u}`))?.[1]);
    expect(commands.sort()).toEqual(['backup erasure-log', 'backup logical', 'backup offsite', 'backup physical', 'drill']);
    for (const c of commands) expect(USAGE).toContain(c === 'drill' ? '  drill' : 'backup init | physical | logical | offsite | erasure-log');
    const calendar = (u: string): string => /OnCalendar=(.+)/.exec(read(`deploy/systemd/${u}.timer`))?.[1] ?? '';
    expect(calendar('jeeta-backup-physical')).toBe('*-*-* *:05:00');
    expect(calendar('jeeta-backup-offsite')).toBe('*-*-* *:20:00');
    expect(calendar('jeeta-backup-logical')).toBe('*-*-* 02:35:00');
    expect(calendar('jeeta-restore-drill')).toBe('*-*-01 04:30:00');
    expect(HOST_JOB_RULES['backup-physical'].everyMs).toBe(3_600_000);
    expect(HOST_JOB_RULES['restore-drill'].staleAfterMs).toBeGreaterThan(31 * 86_400_000);
    expect(read('deploy/systemd/jeeta-erasure-log-ship.path')).toContain('PathChanged=/var/lib/jeeta/conversation/erasure-log.jsonl');
  });
  it('nothing schedules update.sh (spec §12.5: only the operator runs it) and journald is capped at 1 GiB', () => {
    for (const u of readdirSync(path.join(V2, 'deploy', 'systemd'))) expect(read(`deploy/systemd/${u}`)).not.toMatch(/update\.sh|jeeta-ops update/);
    expect(read('deploy/host/journald/50-jeeta.conf')).toMatch(/^SystemMaxUse=1G$/m);
    expect(JSON.parse(read('deploy/host/docker/daemon.json'))).toEqual({ 'log-driver': 'json-file', 'log-opts': { 'max-size': '20m', 'max-file': '5' }, 'live-restore': true });
  });
});
```

`v2/deploy/ops/test/ops/install-host.ops.spec.ts` (Debian container with recording stubs for `systemctl` and `docker`; downloads the Node tarball once into the OS temp directory and installs `xz-utils` in the container):

```ts
// install-host.sh → again → uninstall → again → purge, in a Debian container whose systemctl and docker are recording
// stubs (only the machine has real ones): the reversible pair of R5, the owners and modes of the directories, the pinned
// Node unpacked only after its SHA-256 matched, the wrappers running the installed tools, /etc/jeeta/phone left to
// plan 05. Downloads the Node tarball once (nodejs.org) and installs xz-utils in the container (Debian mirror).
import { execFileSync } from 'node:child_process';
import { chmodSync, cpSync, existsSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { docker, labelArgs, requireDocker } from '@jeeta/test-kit';
import { sampleManifest } from '../unit/fixtures';

const V2 = path.join(__dirname, '..', '..', '..', '..');
const NODE_IMAGE = 'node:24.21.0-bookworm-slim@sha256:0e0ff40c39bc087845bfb27465a0df4ea419520094bc35842ff83dd8cbe6f9b6';
const TARBALL = path.join(tmpdir(), 'jeeta-ops-node-v24.21.0-linux-x64.tar.xz');
const root = mkdtempSync(path.join(tmpdir(), 'jeeta-ops-install-'));
afterAll(() => rmSync(root, { recursive: true, force: true }));

const CHECK = `set -e
apt-get update -qq >/dev/null && apt-get install -y -qq --no-install-recommends xz-utils >/dev/null
mkdir -p /stubs
printf '#!/bin/sh\\necho "systemctl $*" >> /calls.log\\n[ "$1" = list-unit-files ] && echo "$2 enabled"\\nexit 0\\n' > /stubs/systemctl
printf '#!/bin/sh\\nexit 0\\n' > /stubs/docker
chmod +x /stubs/systemctl /stubs/docker
export PATH=/stubs:$PATH
cp -r /src /bundle
/bundle/deploy/host/install-host.sh --node-tarball /node.tar.xz | tail -1
: > /calls.log; /bundle/deploy/host/install-host.sh | tail -1; echo "journald restarts on re-run: $(grep -c 'restart systemd-journald' /calls.log || true)"
stat -c '%a %u:%g %n' /var/lib/jeeta/ops/sigstore /var/lib/jeeta/conversation /var/lib/jeeta-monitor /etc/jeeta/backup /usr/local/sbin/jeeta-ops /opt/jeeta/bin/update.sh /etc/systemd/system/jeeta-restore-drill.timer
stat -c '%a %U %G %n' /var/lib/jeeta/jobs
/usr/local/sbin/jeeta-ops status
/usr/local/sbin/jeeta stop-all
/opt/jeeta/bin/update.sh v2-0.1.0 2>/dev/null || echo "update.sh exit $?"
/bundle/deploy/host/uninstall-host.sh | tail -1; /bundle/deploy/host/uninstall-host.sh | tail -1
ls /usr/local/sbin/jeeta-ops /opt/jeeta/node 2>&1 | grep -c 'No such file'
mkdir -p /etc/jeeta/phone && echo 'A=1' > /etc/jeeta/phone/phone.env
/bundle/deploy/host/uninstall-host.sh --purge | tail -1
ls -A /etc/jeeta; ls -d /var/lib/jeeta /opt/jeeta 2>&1 | grep -c 'No such file'; getent group jeeta-jobs || echo "group removed"
`;

beforeAll(async () => {
  await requireDocker();
  if (!existsSync(TARBALL)) execFileSync('curl', ['-fsSLo', TARBALL, 'https://nodejs.org/dist/v24.21.0/node-v24.21.0-linux-x64.tar.xz']);
  const bundle = path.join(root, 'bundle');
  mkdirSync(path.join(bundle, 'tools', 'ops', 'dist', 'composition'), { recursive: true });
  mkdirSync(path.join(bundle, 'tools', 'jeeta', 'dist'), { recursive: true });
  cpSync(path.join(V2, 'deploy', 'host'), path.join(bundle, 'deploy', 'host'), { recursive: true });
  cpSync(path.join(V2, 'deploy', 'systemd'), path.join(bundle, 'deploy', 'systemd'), { recursive: true });
  writeFileSync(path.join(bundle, 'release.json'), JSON.stringify(sampleManifest({ tag: 'jeeta2-0.0.1' })));
  writeFileSync(path.join(bundle, 'tools', 'ops', 'dist', 'composition', 'cli.js'), "process.stdout.write('ops stub ' + process.argv.slice(2).join(' ') + '\\n'); process.exit(process.argv[2] === 'update' ? 1 : 0);\n");
  writeFileSync(path.join(bundle, 'tools', 'jeeta', 'dist', 'cli.js'), "process.stdout.write('jeeta stub ' + process.argv.slice(2).join(' ') + '\\n');\n");
  writeFileSync(path.join(root, 'check.sh'), CHECK);
  chmodSync(path.join(root, 'check.sh'), 0o755);
});

describe('install-host.sh / uninstall-host.sh', () => {
  it('installs, re-installs without churn, removes exactly what it installed, and purges all but the phone’s files', async () => {
    const out = await docker(['run', '--rm', ...labelArgs(), '-v', `${path.join(root, 'bundle')}:/src:ro`, '-v', `${TARBALL}:/node.tar.xz:ro`,
      '-v', `${path.join(root, 'check.sh')}:/check.sh:ro`, NODE_IMAGE, 'bash', '/check.sh'], { timeoutMs: 900_000 });
    expect(out.split('\n')).toEqual([
      'install-host: OK (node v24.21.0)',
      'install-host: OK (node v24.21.0)',
      'journald restarts on re-run: 0',
      '700 65532:65532 /var/lib/jeeta/ops/sigstore',
      '750 10140:10140 /var/lib/jeeta/conversation',
      '700 10160:10160 /var/lib/jeeta-monitor',
      '700 0:0 /etc/jeeta/backup',
      '755 0:0 /usr/local/sbin/jeeta-ops',
      '755 0:0 /opt/jeeta/bin/update.sh',
      '644 0:0 /etc/systemd/system/jeeta-restore-drill.timer',
      '775 root jeeta-jobs /var/lib/jeeta/jobs',
      'ops stub status',
      'jeeta stub stop-all',
      'update.sh exit 2',
      'uninstall-host: OK',
      'uninstall-host: OK',
      '2',
      'uninstall-host: OK',
      'phone',
      '2',
      'group removed',
    ]);
  });
});
```

- [ ] **Step 2: Run them and see them fail**

Run: `pnpm --filter @jeeta/ops exec jest --config jest.config.cjs test/unit/host-install.spec.ts`
Expected: FAIL — `ENOENT: no such file or directory, open '…/v2/deploy/host/host-files.txt'`.

- [ ] **Step 3: Write the host files**

`v2/deploy/host/install-host.sh`:

```bash
#!/usr/bin/env bash
# v2/deploy/host/install-host.sh — the host side of Jeeta v2, from an unpacked deploy bundle (R1, R5): the pinned Node
# of the host tools, the tools themselves, their wrappers, update.sh, the host jobs' units and timers, journald's cap,
# the directories the services and jobs own. Re-runnable (it changes only what differs); reverted by uninstall-host.sh.
# Runbook: docs/runbooks/machine-setup.md §6. Run as root:
#   sudo <bundle>/deploy/host/install-host.sh [--bundle <bundle>] [--node-tarball <node-v24.21.0-linux-x64.tar.xz>]
# Every removal below names a literal path under /opt/jeeta: nothing is derived from a variable that could be empty.
set -euo pipefail

readonly NODE_VERSION=24.21.0
# nodejs.org/dist/v24.21.0/SHASUMS256.txt, read 2026-10-03
readonly NODE_SHA256=fd8e59d5a511510f6a298afb548f18c7d2b1be404d8b4a27d94fbe49f56cb2d6
BUNDLE="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
NODE_TARBALL=""
die() { echo "install-host: $*" >&2; exit 1; }
step() { echo "== $*"; }

while [ $# -gt 0 ]; do
  case "$1" in
    --bundle) BUNDLE="${2:-}"; shift 2 ;;
    --node-tarball) NODE_TARBALL="${2:-}"; shift 2 ;;
    *) die "unknown argument: $1" ;;
  esac
done
[ "$(id -u)" -eq 0 ] || die "run as root (sudo)"
[ -f "$BUNDLE/release.json" ] && [ -f "$BUNDLE/deploy/host/host-files.txt" ] && [ -f "$BUNDLE/tools/ops/dist/composition/cli.js" ] \
  && [ -f "$BUNDLE/tools/jeeta/dist/cli.js" ] || die "$BUNDLE is not an unpacked deploy bundle"
for b in install getent groupadd systemctl tar xz sha256sum cmp; do command -v "$b" >/dev/null || die "missing command: $b"; done
TMP="$(mktemp -d)"
trap 'rm -rf -- "${TMP:?}"' EXIT
JOURNALD_CHANGED=0

step "group jeeta-jobs (contracts §9.4)"
getent group jeeta-jobs >/dev/null || groupadd --system jeeta-jobs

step "directories (R5)"
install -d -o root -g root -m 0755 /etc/jeeta /etc/jeeta/env /etc/jeeta/ops /etc/jeeta/secrets /etc/jeeta/nats \
  /opt/jeeta /opt/jeeta/bin /opt/jeeta/releases /var/lib/jeeta /etc/systemd/journald.conf.d
install -d -o root -g root -m 0700 /etc/jeeta/backup /etc/jeeta/nats/keys /var/lib/jeeta/ops /var/lib/jeeta/backup \
  /var/lib/jeeta/backup/staging /var/lib/jeeta/backup/drill /var/lib/jeeta/backup/pre-restore /var/lib/jeeta/backup/restic-cache
install -d -o 65532 -g 65532 -m 0700 /var/lib/jeeta/ops/sigstore
install -d -o root -g jeeta-jobs -m 0775 /var/lib/jeeta/jobs
install -d -o 10140 -g 10140 -m 0750 /var/lib/jeeta/conversation
install -d -o 10160 -g 10160 -m 0700 /var/lib/jeeta-monitor
install -d -o root -g root -m 0750 /var/log/jeeta

step "Node $NODE_VERSION for the host tools"
if [ "$(/opt/jeeta/node/bin/node --version 2>/dev/null || true)" != "v$NODE_VERSION" ]; then
  if [ -z "$NODE_TARBALL" ]; then
    command -v curl >/dev/null || die "missing command: curl (or pass --node-tarball)"
    curl -fsSLo "$TMP/node.tar.xz" "https://nodejs.org/dist/v$NODE_VERSION/node-v$NODE_VERSION-linux-x64.tar.xz"
    NODE_TARBALL="$TMP/node.tar.xz"
  fi
  echo "$NODE_SHA256  $NODE_TARBALL" | sha256sum -c - >/dev/null || die "the Node tarball does not match the pinned SHA-256"
  rm -rf /opt/jeeta/node.new
  install -d -o root -g root -m 0755 /opt/jeeta/node.new
  tar -xJf "$NODE_TARBALL" -C /opt/jeeta/node.new --strip-components=1 --no-same-owner
  rm -rf /opt/jeeta/node
  mv /opt/jeeta/node.new /opt/jeeta/node
fi
[ "$(/opt/jeeta/node/bin/node --version)" = "v$NODE_VERSION" ] || die "node is not v$NODE_VERSION"

step "host tools of $(sed -n 's/.*"tag": *"\([^"]*\)".*/\1/p' "$BUNDLE/release.json")"
rm -rf /opt/jeeta/tools.new /opt/jeeta/tools.old
install -d -o root -g root -m 0755 /opt/jeeta/tools.new
cp -a "$BUNDLE/tools/ops" "$BUNDLE/tools/jeeta" /opt/jeeta/tools.new/
chown -R root:root /opt/jeeta/tools.new
chmod -R u=rwX,go=rX /opt/jeeta/tools.new
if [ -d /opt/jeeta/tools ]; then mv /opt/jeeta/tools /opt/jeeta/tools.old; fi
mv /opt/jeeta/tools.new /opt/jeeta/tools
rm -rf /opt/jeeta/tools.old

step "units, wrappers and drop-ins (deploy/host/host-files.txt)"
while read -r mode owner src dest; do
  case "$mode" in '' | '#'*) continue ;; esac
  if ! cmp -s "$BUNDLE/$src" "$dest"; then
    case "$dest" in /etc/systemd/journald.conf.d/*) JOURNALD_CHANGED=1 ;; esac
  fi
  install -o "${owner%%:*}" -g "${owner##*:}" -m "$mode" "$BUNDLE/$src" "$dest"
done < "$BUNDLE/deploy/host/host-files.txt"

step "systemd"
systemctl daemon-reload
if [ "$JOURNALD_CHANGED" -eq 1 ]; then systemctl restart systemd-journald.service; fi
systemctl enable --now jeeta-backup-physical.timer jeeta-backup-logical.timer jeeta-backup-offsite.timer \
  jeeta-restore-drill.timer jeeta-erasure-log-ship.timer jeeta-erasure-log-ship.path
echo "install-host: OK (node v$NODE_VERSION)"
```

`v2/deploy/host/uninstall-host.sh`:

```bash
#!/usr/bin/env bash
# v2/deploy/host/uninstall-host.sh — reverts install-host.sh (runbook docs/runbooks/machine-setup.md "Removal").
#   sudo <bundle>/deploy/host/uninstall-host.sh           code, units, wrappers and drop-ins only
#   sudo <bundle>/deploy/host/uninstall-host.sh --purge   also the releases, the configuration and secrets under
#                                                         /etc/jeeta (not /etc/jeeta/phone, plan 05's), the data
#                                                         directories and the group; the compose stack must be down
# Re-runnable: a step whose target is already gone is a no-op. Every removal names a literal path.
set -euo pipefail

BUNDLE="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
die() { echo "uninstall-host: $*" >&2; exit 1; }
step() { echo "== $*"; }

PURGE=0
case "${1:-}" in
  '') ;;
  --purge) PURGE=1 ;;
  *) die "unknown argument: $1" ;;
esac
[ "$(id -u)" -eq 0 ] || die "run as root (sudo)"
if [ "$PURGE" -eq 1 ] && command -v docker >/dev/null && [ -n "$(docker ps -aq --filter label=com.docker.compose.project=jeeta-v2)" ]; then
  die "the jeeta-v2 compose stack still has containers: stop it first (docker compose -p jeeta-v2 down)"
fi

step "timers and the path unit"
for u in jeeta-backup-physical.timer jeeta-backup-logical.timer jeeta-backup-offsite.timer jeeta-restore-drill.timer \
  jeeta-erasure-log-ship.timer jeeta-erasure-log-ship.path; do
  if systemctl list-unit-files "$u" --no-legend 2>/dev/null | grep -q "^$u"; then systemctl disable --now "$u"; fi
done

step "units, wrappers and drop-ins (deploy/host/host-files.txt)"
while read -r mode _owner _src dest; do
  case "$mode" in '' | '#'*) continue ;; esac
  case "$dest" in
    /etc/systemd/system/jeeta-* | /etc/systemd/journald.conf.d/50-jeeta.conf | /usr/local/sbin/jeeta* | /opt/jeeta/bin/*) rm -f -- "$dest" ;;
    *) die "refusing to remove $dest: not a path install-host.sh owns" ;;
  esac
done < "$BUNDLE/deploy/host/host-files.txt"
systemctl daemon-reload
systemctl restart systemd-journald.service

step "code (/opt/jeeta/node, /opt/jeeta/tools, /opt/jeeta/bin)"
rm -rf /opt/jeeta/node /opt/jeeta/tools /opt/jeeta/bin

if [ "$PURGE" -eq 1 ]; then
  step "releases, configuration, data directories and the group (--purge)"
  rm -rf /opt/jeeta /var/lib/jeeta /var/lib/jeeta-monitor /var/log/jeeta
  if [ -d /etc/jeeta ]; then find /etc/jeeta -mindepth 1 -maxdepth 1 ! -name phone -exec rm -rf -- {} +; fi
  rmdir /etc/jeeta 2>/dev/null || true
  if getent group jeeta-jobs >/dev/null; then groupdel jeeta-jobs; fi
else
  echo "   kept /opt/jeeta/releases, /etc/jeeta, /var/lib/jeeta, /var/lib/jeeta-monitor and /var/log/jeeta (pass --purge to remove them)"
fi
echo "uninstall-host: OK"
```

`v2/deploy/host/host-files.txt`:

```text
# v2/deploy/host/host-files.txt — every file install-host.sh installs and uninstall-host.sh removes (R5, R6, R8).
# Columns: mode owner:group source (relative to the bundle root, which mirrors v2/) destination
0644 root:root deploy/systemd/jeeta-backup-physical.service /etc/systemd/system/jeeta-backup-physical.service
0644 root:root deploy/systemd/jeeta-backup-physical.timer /etc/systemd/system/jeeta-backup-physical.timer
0644 root:root deploy/systemd/jeeta-backup-logical.service /etc/systemd/system/jeeta-backup-logical.service
0644 root:root deploy/systemd/jeeta-backup-logical.timer /etc/systemd/system/jeeta-backup-logical.timer
0644 root:root deploy/systemd/jeeta-backup-offsite.service /etc/systemd/system/jeeta-backup-offsite.service
0644 root:root deploy/systemd/jeeta-backup-offsite.timer /etc/systemd/system/jeeta-backup-offsite.timer
0644 root:root deploy/systemd/jeeta-restore-drill.service /etc/systemd/system/jeeta-restore-drill.service
0644 root:root deploy/systemd/jeeta-restore-drill.timer /etc/systemd/system/jeeta-restore-drill.timer
0644 root:root deploy/systemd/jeeta-erasure-log-ship.service /etc/systemd/system/jeeta-erasure-log-ship.service
0644 root:root deploy/systemd/jeeta-erasure-log-ship.path /etc/systemd/system/jeeta-erasure-log-ship.path
0644 root:root deploy/systemd/jeeta-erasure-log-ship.timer /etc/systemd/system/jeeta-erasure-log-ship.timer
0644 root:root deploy/host/journald/50-jeeta.conf /etc/systemd/journald.conf.d/50-jeeta.conf
0755 root:root deploy/host/bin/jeeta-ops /usr/local/sbin/jeeta-ops
0755 root:root deploy/host/bin/jeeta /usr/local/sbin/jeeta
0755 root:root deploy/host/update.sh /opt/jeeta/bin/update.sh
```

`v2/deploy/host/update.sh`:

```bash
#!/usr/bin/env bash
# /opt/jeeta/bin/update.sh — spec §12.5: pull-based, run ONLY by the operator (no timer), one explicit release tag.
#   sudo /opt/jeeta/bin/update.sh <jeeta2-tag> [--first-install] [--rehearse-rollback]
# `jeeta-ops update` verifies every signature and signer before anything changes, runs the one-shot migrations, restarts
# the services in order, waits at most 180 s for the monitor's green, and otherwise runs the down.sql of exactly the
# migrations it applied and returns to the previous images. After a successful update the host tools, units and
# wrappers of the new release are installed. The work runs in the transient unit jeeta-update.service: a dropped SSH
# session or Ctrl-C stops only the watching, never the update half-way. Exit 0 = updated or already active; 1 = refused
# or rolled back (the log under /var/log/jeeta says why); 2 = usage, or another update is running.
set -euo pipefail
die() { echo "update.sh: $*" >&2; exit 2; }
[ "$(id -u)" -eq 0 ] || die "run as root (sudo)"
TAG="${1:-}"
case "$TAG" in
  jeeta2-*) shift ;;
  *) die "usage: update.sh <jeeta2-tag> [--first-install] [--rehearse-rollback]" ;;
esac
for a in "$@"; do
  case "$a" in --first-install | --rehearse-rollback) ;; *) die "unknown option: $a" ;; esac
done

if [ "${JEETA_UPDATE_DETACHED:-0}" = 1 ]; then
  # Inside jeeta-update.service: stdout and stderr already go to the log file.
  exec 9>/run/lock/jeeta-update.lock
  flock -n 9 || die "another update is running"
  set +e
  /usr/local/sbin/jeeta-ops update "$TAG" "$@"
  rc=$?
  set -e
  if [ "$rc" -eq 0 ] && [ "$(readlink /opt/jeeta/current || true)" = "/opt/jeeta/releases/$TAG" ]; then
    "/opt/jeeta/releases/$TAG/deploy/host/install-host.sh" --bundle "/opt/jeeta/releases/$TAG"
  fi
  exit "$rc"
fi

if systemctl is-active --quiet jeeta-update.service; then
  die "another update is running; follow it: sudo tail -f \"\$(ls -t /var/log/jeeta/update-*.log | head -n 1)\""
fi
install -d -o root -g root -m 0750 /var/log/jeeta
LOG="/var/log/jeeta/update-$(date -u +%Y%m%dT%H%M%SZ)-$TAG.log"
install -o root -g root -m 0640 /dev/null "$LOG"
tail -n +1 -F "$LOG" 2>/dev/null &
TAIL=$!
set +e
systemd-run --quiet --wait --collect --unit jeeta-update --service-type=exec \
  --setenv=JEETA_UPDATE_DETACHED=1 --setenv=HOME=/root \
  --property=StandardOutput=append:"$LOG" --property=StandardError=append:"$LOG" \
  /opt/jeeta/bin/update.sh "$TAG" "$@"
rc=$?
set -e
sleep 1
kill "$TAIL" 2>/dev/null || true
exit "$rc"
```

`v2/deploy/host/bin/jeeta-ops`:

```sh
#!/bin/sh
# /usr/local/sbin/jeeta-ops (R5): the operations tool of the installed host tools, on the pinned host Node. Run as root.
set -eu
exec /opt/jeeta/node/bin/node /opt/jeeta/tools/ops/dist/composition/cli.js "$@"
```

`v2/deploy/host/bin/jeeta`:

```sh
#!/bin/sh
# /usr/local/sbin/jeeta (plan 07's `jeeta stop-all`, spec §8.5), installed with the host tools. Run as root.
set -eu
exec /opt/jeeta/node/bin/node /opt/jeeta/tools/jeeta/dist/cli.js "$@"
```

`v2/deploy/host/journald/50-jeeta.conf`:

```ini
# /etc/systemd/journald.conf.d/50-jeeta.conf (R8, spec §9.7): the journal shares the one disk.
[Journal]
SystemMaxUse=1G
```

`v2/deploy/host/docker/daemon.json` (the machine runbook writes the same line to `/etc/docker/daemon.json`; audit A4 checks it):

```json
{"log-driver":"json-file","log-opts":{"max-size":"20m","max-file":"5"},"live-restore":true}
```

`v2/deploy/host/ops.env.example`:

```text
# Template of /etc/jeeta/ops/ops.env (root, 0644; R5): where releases come from. No secret here.
# ghcr.io/<owner>, lower case
JEETA_REGISTRY=ghcr.io/<owner>
# <owner>/<repo> of the public repository whose .github/workflows/v2-ci.yml signs the images (R3)
JEETA_REPOSITORY=<owner>/<repo>
```

`v2/deploy/host/backup.env.example`:

```text
# Template of /etc/jeeta/backup/backup.env (root, 0600; R5, R7): the two off-site repositories and the owner's offline
# age recipient. The restic password and the S3 keys are NOT here: they are 0400 files typed in with
# `jeeta-ops secrets put backup/restic-password` (and backup/s3-access-key-id, backup/s3-secret-access-key).
RESTIC_REPOSITORY=s3:https://<s3 endpoint>/<bucket>/jeeta-v2-data
RESTIC_ERASURE_REPOSITORY=s3:https://<s3 endpoint>/<bucket>/jeeta-v2-erasure-log
JEETA_BACKUP_AGE_RECIPIENT=<the age1… public key printed by age-keygen on the owner's offline computer>
```

The five service units share one shape; only the description, the command and the time budget differ.
`v2/deploy/systemd/jeeta-backup-physical.service`:

```ini
# v2/deploy/systemd/jeeta-backup-physical.service (R6; contracts §9.4: writes /var/lib/jeeta/jobs/backup-physical.json at its start and end)
[Unit]
Description=Jeeta v2 hourly cluster-consistent physical backup (spec §12.6)
Wants=docker.service
After=docker.service network-online.target
[Service]
Type=oneshot
ExecStart=/usr/local/sbin/jeeta-ops backup physical
TimeoutStartSec=3600
Nice=10
IOSchedulingClass=idle
NoNewPrivileges=yes
PrivateTmp=yes
ProtectHome=yes
ProtectSystem=full
# the docker CLI's configuration directory (ProtectHome hides /root)
Environment=DOCKER_CONFIG=/var/lib/jeeta/ops/docker
```

`v2/deploy/systemd/jeeta-backup-logical.service`:

```ini
# v2/deploy/systemd/jeeta-backup-logical.service (R6; contracts §9.4: writes /var/lib/jeeta/jobs/backup-logical.json at its start and end)
[Unit]
Description=Jeeta v2 daily logical dumps and the age-encrypted secret package (spec §12.6, §10.2)
Wants=docker.service
After=docker.service network-online.target
[Service]
Type=oneshot
ExecStart=/usr/local/sbin/jeeta-ops backup logical
TimeoutStartSec=7200
Nice=10
IOSchedulingClass=idle
NoNewPrivileges=yes
PrivateTmp=yes
ProtectHome=yes
ProtectSystem=full
# the docker CLI's configuration directory (ProtectHome hides /root)
Environment=DOCKER_CONFIG=/var/lib/jeeta/ops/docker
```

`v2/deploy/systemd/jeeta-backup-offsite.service`:

```ini
# v2/deploy/systemd/jeeta-backup-offsite.service (R6; contracts §9.4: writes /var/lib/jeeta/jobs/backup-offsite.json at its start and end)
[Unit]
Description=Jeeta v2 off-site copy of the staged backups with restic (spec §12.6)
Wants=docker.service
After=docker.service network-online.target
[Service]
Type=oneshot
ExecStart=/usr/local/sbin/jeeta-ops backup offsite
TimeoutStartSec=10800
Nice=10
IOSchedulingClass=idle
NoNewPrivileges=yes
PrivateTmp=yes
ProtectHome=yes
ProtectSystem=full
# the docker CLI's configuration directory (ProtectHome hides /root)
Environment=DOCKER_CONFIG=/var/lib/jeeta/ops/docker
```

`v2/deploy/systemd/jeeta-restore-drill.service`:

```ini
# v2/deploy/systemd/jeeta-restore-drill.service (R6; contracts §9.4: writes /var/lib/jeeta/jobs/restore-drill.json at its start and end)
[Unit]
Description=Jeeta v2 monthly automatic restore drill (spec §12.6)
Wants=docker.service
After=docker.service network-online.target
[Service]
Type=oneshot
ExecStart=/usr/local/sbin/jeeta-ops drill
TimeoutStartSec=10800
Nice=10
IOSchedulingClass=idle
NoNewPrivileges=yes
PrivateTmp=yes
ProtectHome=yes
ProtectSystem=full
# the docker CLI's configuration directory (ProtectHome hides /root)
Environment=DOCKER_CONFIG=/var/lib/jeeta/ops/docker
```

`v2/deploy/systemd/jeeta-erasure-log-ship.service`:

```ini
# v2/deploy/systemd/jeeta-erasure-log-ship.service (R6; contracts §9.4: writes /var/lib/jeeta/jobs/erasure-log-ship.json at its start and end)
[Unit]
Description=Jeeta v2 off-site copy of the erasure log (spec §10.4)
Wants=docker.service
After=docker.service network-online.target
[Service]
Type=oneshot
ExecStart=/usr/local/sbin/jeeta-ops backup erasure-log
TimeoutStartSec=1800
Nice=10
IOSchedulingClass=idle
NoNewPrivileges=yes
PrivateTmp=yes
ProtectHome=yes
ProtectSystem=full
# the docker CLI's configuration directory (ProtectHome hides /root)
Environment=DOCKER_CONFIG=/var/lib/jeeta/ops/docker
```

`v2/deploy/systemd/jeeta-backup-physical.timer`:

```ini
# v2/deploy/systemd/jeeta-backup-physical.timer (R6)
[Unit]
Description=Jeeta v2 hourly physical backup
[Timer]
OnCalendar=*-*-* *:05:00
Persistent=true
AccuracySec=1min
[Install]
WantedBy=timers.target
```

`v2/deploy/systemd/jeeta-backup-logical.timer`:

```ini
# v2/deploy/systemd/jeeta-backup-logical.timer (R6)
[Unit]
Description=Jeeta v2 daily logical backup
[Timer]
OnCalendar=*-*-* 02:35:00
Persistent=true
AccuracySec=1min
[Install]
WantedBy=timers.target
```

`v2/deploy/systemd/jeeta-backup-offsite.timer`:

```ini
# v2/deploy/systemd/jeeta-backup-offsite.timer (R6)
[Unit]
Description=Jeeta v2 hourly off-site copy
[Timer]
OnCalendar=*-*-* *:20:00
Persistent=true
AccuracySec=1min
[Install]
WantedBy=timers.target
```

`v2/deploy/systemd/jeeta-restore-drill.timer`:

```ini
# v2/deploy/systemd/jeeta-restore-drill.timer (R6)
[Unit]
Description=Jeeta v2 monthly restore drill
[Timer]
OnCalendar=*-*-01 04:30:00
Persistent=true
AccuracySec=1min
[Install]
WantedBy=timers.target
```

`v2/deploy/systemd/jeeta-erasure-log-ship.timer`:

```ini
# v2/deploy/systemd/jeeta-erasure-log-ship.timer (R6)
[Unit]
Description=Jeeta v2 daily backstop of the erasure-log copy
[Timer]
OnCalendar=*-*-* 03:50:00
Persistent=true
AccuracySec=1min
[Install]
WantedBy=timers.target
```

`v2/deploy/systemd/jeeta-erasure-log-ship.path`:

```ini
# v2/deploy/systemd/jeeta-erasure-log-ship.path (spec §10.4 "dosya her değiştiğinde dış depoya … gönderilir"): the
# conversation appends one line per erasure to CONV_ERASURE_LOG_FILE; every close after a write starts the copy.
[Unit]
Description=Jeeta v2 erasure log changed
[Path]
PathChanged=/var/lib/jeeta/conversation/erasure-log.jsonl
Unit=jeeta-erasure-log-ship.service
[Install]
WantedBy=paths.target
```

Make the scripts executable (git records the mode): `chmod 0755 deploy/host/install-host.sh deploy/host/uninstall-host.sh deploy/host/update.sh deploy/host/bin/jeeta-ops deploy/host/bin/jeeta`.

- [ ] **Step 4: Run them and see them pass; check the unit syntax**

Run: `pnpm --filter @jeeta/ops exec jest --config jest.config.cjs test/unit/host-install.spec.ts && bash -n deploy/host/install-host.sh && bash -n deploy/host/uninstall-host.sh && bash -n deploy/host/update.sh && sh -n deploy/host/bin/jeeta-ops && sh -n deploy/host/bin/jeeta`
Expected: `Tests: 5 passed, 5 total`; the syntax checks print nothing.

On a machine with systemd (any developer's Linux), the unit files parse — the copy points `ExecStart` at `/bin/true` because `jeeta-ops` is not installed there:

```bash
D=$(mktemp -d) && cp deploy/systemd/jeeta-backup-* deploy/systemd/jeeta-restore-drill.* deploy/systemd/jeeta-erasure-log-ship.* "$D"/ \
  && sed -i 's#/usr/local/sbin/jeeta-ops#/bin/true#' "$D"/*.service && (cd "$D" && systemd-analyze verify --man=no ./*.service ./*.timer ./*.path); echo "exit $?"; rm -r -- "$D"
```

Expected: `exit 0` with no output.

Run: `pnpm --filter @jeeta/ops exec jest --config jest.ops.config.cjs test/ops/install-host.ops.spec.ts`
Expected: `Tests: 1 passed, 1 total` (about a minute): install → install again without restarting journald → the owners and modes of R5 → the wrappers run the installed tools on the pinned Node → `update.sh v2-0.1.0` refused with exit 2 → uninstall twice → purge, which keeps only `/etc/jeeta/phone` and removes the group.

- [ ] **Step 5: Commit**

```bash
cd ..
git add v2/deploy/host v2/deploy/systemd/jeeta-backup-physical.service v2/deploy/systemd/jeeta-backup-physical.timer v2/deploy/systemd/jeeta-backup-logical.service v2/deploy/systemd/jeeta-backup-logical.timer v2/deploy/systemd/jeeta-backup-offsite.service v2/deploy/systemd/jeeta-backup-offsite.timer v2/deploy/systemd/jeeta-restore-drill.service v2/deploy/systemd/jeeta-restore-drill.timer v2/deploy/systemd/jeeta-erasure-log-ship.service v2/deploy/systemd/jeeta-erasure-log-ship.path v2/deploy/systemd/jeeta-erasure-log-ship.timer v2/deploy/ops/test/unit/host-install.spec.ts v2/deploy/ops/test/ops/install-host.ops.spec.ts
git commit -m "feat(v2-deploy): reversible host install, update.sh and the backup, drill and erasure-log units"
cd v2
```

---

### Task 20: CI — the `ops` lane and the `release` job on `jeeta2-*` tags

Spec §12.5 ("imzalı imajlar"), §13.1 (a missing piece of infrastructure fails a lane, never skips), §13.3 (v2 tags never
start with `v`; v1's `deploy.yml` fires on `v*.*.*`); contracts §9.6 with R1, R2. Plan 01c's header comment of
`v2-ci.yml` already names this job ("release on jeeta2-* tags (plan 10)"). Two GitHub facts the design rests on: path
filters are not evaluated for tag pushes, so a `jeeta2-*` push runs every lane even though `paths` is set; and `needs`
can name only jobs of the same workflow — which is why the emulator lane is the job `emulator` of `v2-ci.yml` (plan 05,
extended by plan 11; contracts D321): it always reports a result and runs its steps on every `jeeta2-*` tag, so the
release waits for it like for every other lane of `v2 CI`.
The release job is the only place with `packages: write` and `id-token: write`; it signs keylessly with the workflow's
OIDC identity, which is exactly the identity `update.sh` verifies (R2), so a signature made anywhere else — a laptop, a
fork, another workflow, another tag — fails `SIGNATURE_MISMATCH` on the machine.

**Files:**
- Modify: `.github/workflows/v2-ci.yml` (the `on.push` trigger; two jobs appended)
- Test: `v2/deploy/ops/test/unit/ci-workflow.spec.ts` (unit lane: every other job — plan 05's `emulator` included, and any lane a later plan adds — must be in `release.needs`, or a release could ship past a red lane)

**Interfaces:**
- Consumes: plan 01c — `.github/workflows/v2-ci.yml` (jobs `typecheck-lint`, `architecture`, `unit`, `contract`, `migration`, `compose-smoke`), `.github/actions/v2-setup`; plan 04 — job `console`; plan 05 — job `emulator` (contracts D321; plan 11 extends it later without renaming it); plan 09 — job `compose-smoke` as it modified it; Task 1 — script `test:ops`; Task 17 — `jeeta-ops release`.
- Produces: job `ops` (lane, every push and pull request touching `v2/**`); job `release` (only `refs/tags/jeeta2-*`, after every other job): 14 images `ghcr.io/<owner>/jeeta-v2-<name>@sha256:…` signed keylessly, the last of them the deploy bundle `jeeta-v2-deploy:<tag>`; the test `ci-workflow.spec.ts` every later plan that adds a job must keep green.

- [ ] **Step 0: The permanent guard, failing**

`v2/deploy/ops/test/unit/ci-workflow.spec.ts`:

```ts
// Spec §12.5, §13.3: the release job signs only after every lane of the same run is green, and only on jeeta2-* tags.
// The release job is the last of v2-ci.yml; every other job (plan 05's emulator included) and any lane a later plan
// appends must be in its `needs`.
import { readFileSync } from 'node:fs';
import path from 'node:path';

const WORKFLOW = path.join(__dirname, '..', '..', '..', '..', '..', '.github', 'workflows', 'v2-ci.yml');

describe('.github/workflows/v2-ci.yml release job (plan 10 Task 20)', () => {
  it('runs only for jeeta2-* tags and needs every other job of the workflow', () => {
    const t = readFileSync(WORKFLOW, 'utf8');
    const body = t.slice(t.indexOf('\njobs:\n'));
    const jobs = (body.match(/^  [a-z0-9-]+(?=:$)/gm) ?? []).map((s) => s.trim());
    const rel = body.indexOf('\n  release:\n');
    expect(rel).toBeGreaterThan(0);
    const releaseBlock = body.slice(rel);
    const needs = (/^    needs: \[(.*)\]$/m.exec(releaseBlock)?.[1] ?? '').split(', ').filter(Boolean);
    expect([...needs].sort()).toEqual(jobs.filter((j) => j !== 'release').sort());
    expect(releaseBlock).toMatch(/^    if: startsWith\(github\.ref, 'refs\/tags\/jeeta2-'\)$/m);
    expect(t).toMatch(/^    tags: \['jeeta2-\*'\]$/m);
    expect(t).not.toMatch(/^\s+tags: \[[^\]]*'v/m);
  });
});
```

Run (from `v2/`): `pnpm --filter @jeeta/ops exec jest --config jest.config.cjs test/unit/ci-workflow.spec.ts`
Expected: FAIL — `expect(received).toBeGreaterThan(expected)` (`Expected: > 0`, `Received: -1`): there is no release job yet.

- [ ] **Step 1: The check, failing**

From the repository root (`cd ..`):

```bash
node - <<'NODE'
const t = require('fs').readFileSync('.github/workflows/v2-ci.yml', 'utf8');
const body = t.slice(t.indexOf('\njobs:\n'));
const jobs = (body.match(/^  [a-z0-9-]+(?=:$)/gm) ?? []).map((s) => s.trim());
const rel = body.indexOf('\n  release:\n');
const needs = rel < 0 ? [] : (body.slice(rel).match(/^    needs: \[(.*)\]$/m) ?? ['', ''])[1].split(', ').filter(Boolean);
console.log('jobs:', jobs.join(' '));
console.log('jeeta2 tags trigger:', /^    tags: \['jeeta2-\*'\]$/m.test(t));
console.log('release needs every other job:', rel >= 0 && [...needs].sort().join(' ') === jobs.filter((j) => j !== 'release').sort().join(' '));
NODE
```

Expected:

```text
jobs: typecheck-lint architecture unit contract migration compose-smoke console emulator
jeeta2 tags trigger: false
release needs every other job: false
```

If the first line lists a job these plans do not name, a later change added a lane: add its id to the `needs` list of
Step 2 too — the release must wait for every lane.

- [ ] **Step 2: Change the workflow**

In `on.push`, directly under `    branches: [main]`, add the line:

```yaml
    tags: ['jeeta2-*']
```

so that the block reads:

```yaml
on:
  push:
    branches: [main]
    tags: ['jeeta2-*']
    paths: ['v2/**', '.github/workflows/v2-ci.yml', '.github/actions/v2-setup/**']
```

Append to `jobs:`, after the last job and at the same indentation:

```yaml
  ops:
    name: ops (restic, cosign, registry, PostgreSQL, images, host install)
    runs-on: ubuntu-24.04
    timeout-minutes: 75
    steps:
      - uses: actions/checkout@v5
      - uses: ./.github/actions/v2-setup
      - name: Docker, buildx and age are required (the suites fail, never skip, without them)
        run: |
          docker version
          docker buildx version
          sudo apt-get update -qq
          sudo apt-get install -y -qq --no-install-recommends age
          age --version
      - run: pnpm build
      - name: the operations tool against real containers (plan 10)
        run: pnpm --filter @jeeta/ops test:ops

  release:
    name: release (images, deploy bundle, keyless signatures)
    # Spec §12.5, §13.3: only a pushed jeeta2-* tag (never v…), only after every other lane of the same run is green.
    if: startsWith(github.ref, 'refs/tags/jeeta2-')
    needs: [typecheck-lint, architecture, unit, contract, migration, compose-smoke, console, emulator, ops]
    runs-on: ubuntu-24.04
    timeout-minutes: 150
    permissions:
      contents: read
      packages: write
      id-token: write
    steps:
      - uses: actions/checkout@v5
        with:
          fetch-depth: 0
      - uses: ./.github/actions/v2-setup
      - uses: sigstore/cosign-installer@v4.1.2
        with:
          cosign-release: v3.1.3
      - name: log in to ghcr.io with the workflow's token
        env:
          GHCR_USER: ${{ github.actor }}
          GHCR_TOKEN: ${{ secrets.GITHUB_TOKEN }}
        run: printf '%s' "$GHCR_TOKEN" | docker login ghcr.io -u "$GHCR_USER" --password-stdin
      - run: pnpm build
      - name: build, push and sign every image of the release (jeeta-ops release, plan 10)
        env:
          TAG: ${{ github.ref_name }}
          COMMIT: ${{ github.sha }}
          OWNER: ${{ github.repository_owner }}
          REPOSITORY: ${{ github.repository }}
        run: >-
          node deploy/ops/dist/composition/cli.js release --tag "$TAG" --commit "$COMMIT"
          --registry "ghcr.io/${OWNER,,}" --repo-dir "$GITHUB_WORKSPACE" --source-url "https://github.com/$REPOSITORY"
```

- [ ] **Step 3: The check, passing; lint the workflow**

Run the command of Step 1 again. Expected:

```text
jobs: typecheck-lint architecture unit contract migration compose-smoke console emulator ops release
jeeta2 tags trigger: true
release needs every other job: true
```

Run (actionlint 1.7.7, pinned by digest; the container is removed when it exits):

```bash
docker run --rm -v "$PWD":/repo -w /repo rhysd/actionlint:1.7.7@sha256:887a259a5a534f3c4f36cb02dca341673c6089431057242cdc931e9f133147e9 .github/workflows/v2-ci.yml; echo "exit $?"
```

Expected: `exit 0` and no finding.

Run: `(cd v2 && pnpm --filter @jeeta/ops exec jest --config jest.config.cjs test/unit/ci-workflow.spec.ts)`
Expected: `Tests: 1 passed, 1 total`.

- [ ] **Step 4: Commit**

Still from the repository root:

```bash
git add .github/workflows/v2-ci.yml v2/deploy/ops/test/unit/ci-workflow.spec.ts
git commit -m "ci(v2-ci): ops lane, and a keyless-signed release only on jeeta2 tags after every lane"
cd v2
```

The first real run of the `release` job needs the owner (a tag ruleset, a pushed tag, the packages made public): Task
23, owner's checks 1–3.

---

### Task 21: The chain end to end — release → verify → bootstrap → backup → off-site → drill

Spec §12.5, §12.6, T19; Review Focus 1 and 3. Every adapter has its own suite; this one proves they fit together the way
the machine uses them, against real containers: the release use case builds, pushes and signs all 13 images and then
the bundle that carries `release.json`; the machine-side fetch verifies the bundle and every image for exactly that tag
and refuses both an unsigned bundle and a signed bundle naming an unsigned image (and then pulls nothing but the bundle);
the bundle's own bootstrap SQL (`deploy/postgres`, plan 01b) creates the five container databases; the physical backup
goes off-site with restic and the erasure log to its own repository; the drill restores the newest off-site snapshot
into a sandbox on an internal network, runs the release's restore-hold image against the copy only (production's
`aiMode` stays `ON`), counts the one erasure record a restore would re-apply, and leaves no container behind.

This task adds no production code: the suite is the deliverable, and a failure names the broken seam between Tasks 7–18.
The images are stand-ins (a `FROM scratch` marker, or the restore-hold stand-in of Task 16); cosign signs with a
throw-away key. The lane needs disk use below 95 %: above it the backup writers refuse with `DISK_CRITICAL` on purpose
(spec §9.7) — a developer machine that full cannot run this suite.

**Files:**
- Test: `v2/deploy/ops/test/ops/ops-chain.ops.spec.ts` (lane `ops`)

**Interfaces:**
- Consumes: Tasks 9–16 (`ReleaseUseCase`, `FetchReleaseUseCase`, `BackupUseCases`, `DrillUseCase`, `BuildxBuilder`, `DockerClusterDb`, `DockerCompose`, `DockerImages`, `DirHostJobStore`, `DiskReleaseStore`, `NodeFileSystem`, `TarAgePackager`, `DockerDrillSandbox`, `DockerRestic`, `CosignSigner`, `CosignVerifier`, `RecordingRunner`, `me`, `startRegistry`, `cosignKeyPair`, `STANDIN_NODE`); plan 01a — `HostJobStatusSchema`, `DEFAULT_TENANT_ID`, `SystemClock`, `RealSleeper`, `docker`, `labelArgs`, `requireDocker`, `TEST_IMAGES`; plan 01b — `v2/deploy/postgres/init/*.sql`.
- Produces: nothing new.

- [ ] **Step 1: Write the suite**

`v2/deploy/ops/test/ops/ops-chain.ops.spec.ts`:

```ts
// The plan's goal end to end against real containers (spec §12.5, §12.6; Review Focus 1 and 3): the release job builds,
// pushes and signs every image of a release and its bundle; the machine side verifies and unpacks it, refusing an
// unsigned bundle and a signed bundle that names an unsigned image; the bundle's own bootstrap SQL creates the five
// container databases; the physical backup goes off-site with restic and the erasure log to its own repository; the
// monthly drill restores the newest off-site snapshot into a sandbox, holds the AI there with the release's
// conversation image, and counts what the erasure log would re-apply. Images are stand-ins (tiny, or the restore-hold
// stand-in); cosign signs with a throw-away key — GitHub's keyless identity for one tag is the owner's check
// (plan 10, Task 23).
// The lane needs < 95 % disk use: above it the backup writers refuse on purpose (spec §9.7).
import { chmodSync, cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { execFileSync } from 'node:child_process';
import { randomBytes } from 'node:crypto';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { RealSleeper, SystemClock } from '@jeeta/kernel';
import { DEFAULT_TENANT_ID, HostJobStatusSchema } from '@jeeta/contracts';
import { docker, labelArgs, requireDocker, TEST_IMAGES } from '@jeeta/test-kit';
import { BackupUseCases } from '../../src/application/backup.use-case';
import { DrillUseCase } from '../../src/application/drill.use-case';
import { FetchReleaseUseCase } from '../../src/application/fetch-release.use-case';
import { ReleaseUseCase } from '../../src/application/release.use-case';
import { BuildxBuilder } from '../../src/adapters/buildx';
import { DockerClusterDb, DockerCompose, DockerImages } from '../../src/adapters/docker';
import { DirHostJobStore, DiskReleaseStore, NodeFileSystem } from '../../src/adapters/host-files';
import { TarAgePackager } from '../../src/adapters/host-tools';
import { DockerDrillSandbox } from '../../src/adapters/postgres-volumes';
import { DockerRestic } from '../../src/adapters/restic';
import { CosignSigner, CosignVerifier } from '../../src/adapters/signing';
import { BUNDLE_IMAGE, digestRef, RELEASE_IMAGES, type AnyImageName, type ReleaseManifest } from '../../src/domain/release';
import { databaseUrl } from '../../src/domain/secrets';
import { me, RecordingRunner } from './support/recording-runner';
import { cosignKeyPair, startRegistry, type TestKeyPair, type TestRegistry } from './support/registry';
import { STANDIN_NODE } from './support/standin';

const V2 = path.join(__dirname, '..', '..', '..', '..');
const id = randomBytes(4).toString('hex');
const root = mkdtempSync(path.join(tmpdir(), 'jeeta-ops-chain-'));
const ctx = path.join(root, 'ctx');
const p = (...parts: string[]): string => path.join(root, ...parts);
const TAG = 'jeeta2-0.0.1';
const COMMIT = 'e2e0'.repeat(10);
const PROJECT = `jeeta-v2-ops-chain-${id}`;
const PG = `jeeta-v2-ops-chain-pg-${id}`;
const SERVICES = ['auth', 'mail', 'conversation', 'agent', 'monitor'] as const;
const PW = (s: string): string => Buffer.from(s.padEnd(24, '.')).toString('hex').slice(0, 48);
const run = new RecordingRunner();
const clock = new SystemClock();
const silent = { info: () => undefined, warn: () => undefined, error: () => undefined };
const files = new NodeFileSystem({ chown: false });
const releases = new DiskReleaseStore(files, { releases: p('releases'), current: p('current'), state: p('ops', 'state.json'), envDir: p('env'), phoneEnv: p('phone.env') }, { uid: -1, gid: -1 });
const jobs = new DirHostJobStore(files, p('jobs'));
const ERASED = (n: number): string => JSON.stringify({
  v: 1, erasureId: `01900000-0000-7000-8000-0000000000e${n}`, tenantId: DEFAULT_TENANT_ID, channelAccountId: '01900000-0000-7000-8000-0000000000a1',
  contactId: '01900000-0000-7000-8000-0000000000c1', mergedContactIds: [], conversationIds: [], channel: 'EMAIL', addressKind: 'EMAIL',
  addressHmac: 'c'.repeat(64), requestedAt: '2026-10-02T10:00:00.000Z',
});
let registry: TestRegistry;
let keys: TestKeyPair;
let manifest: ReleaseManifest;
const builds = Object.fromEntries([...RELEASE_IMAGES, BUNDLE_IMAGE].map((n) => [n,
  n === BUNDLE_IMAGE ? { dockerfile: 'Dockerfile.bundle', target: 'bundle' }
    : n === 'conversation' || n === 'nats-provision' ? { dockerfile: 'Dockerfile.standin', target: 'image' } : { dockerfile: 'Dockerfile.tiny', target: 'image' }])) as Record<AnyImageName, { dockerfile: string; target: string }>;
const psql = (db: string, sql: string): string => execFileSync('docker', ['exec', PG, 'psql', '-U', 'postgres', '-d', db, '-v', 'ON_ERROR_STOP=1', '-Atc', sql], { encoding: 'utf8' }).trim();

beforeAll(async () => {
  await requireDocker();
  for (const dir of ['ctx/bundle/deploy', 'releases', 'ops', 'jobs', 'staging', 'drill', 'cache', 'cosign-cache', 'cred', 'data-repo', 'erasure-repo', 'conversation']) mkdirSync(p(...dir.split('/')), { recursive: true });
  writeFileSync(path.join(ctx, 'marker'), id);
  writeFileSync(path.join(ctx, 'node'), STANDIN_NODE);
  chmodSync(path.join(ctx, 'node'), 0o755);
  writeFileSync(path.join(ctx, 'Dockerfile.tiny'), 'FROM scratch AS image\nCOPY marker /marker\n');
  writeFileSync(path.join(ctx, 'Dockerfile.standin'), `FROM ${TEST_IMAGES.postgres} AS image\nCOPY node /usr/local/bin/node\n`);
  writeFileSync(path.join(ctx, 'Dockerfile.bundle'), 'FROM scratch AS bundle\nCOPY bundle/ /bundle/\n');
  cpSync(path.join(V2, 'deploy', 'postgres'), path.join(ctx, 'bundle', 'deploy', 'postgres'), { recursive: true });
  writeFileSync(p('cred', 'restic-password'), randomBytes(24).toString('hex'), { mode: 0o400 });
  registry = await startRegistry();
  keys = await cosignKeyPair();
}, 600_000);
afterAll(async () => {
  await registry.stop();
  await docker(['rm', '-f', '-v', PG]).catch(() => '');
  await docker(['ps', '-aq', '--filter', `label=jeeta-v2-ops-drill-test=${id}`]).then((ids) => (ids === '' ? '' : docker(['rm', '-f', '-v', ...ids.split('\n')]))).catch(() => '');
  const images = await docker(['image', 'ls', '-q', '--filter', `reference=${registry.host}/acme/*`]).catch(() => '');
  if (images !== '') await docker(['image', 'rm', '-f', ...new Set(images.split('\n'))]).catch(() => '');
  rmSync(root, { recursive: true, force: true });
  rmSync(keys.dir, { recursive: true, force: true });
});

describe('release → verify → backup → off-site → drill', () => {
  it('releases: every image pushed and signed, release.json inside the signed bundle', async () => {
    const r = await new ReleaseUseCase({
      builder: new BuildxBuilder(run, ctx), signer: new CosignSigner(run, { kind: 'key', keyFile: keys.keyFile, password: keys.password, user: me() }),
      git: { isOnMain: () => Promise.resolve(true) }, files, clock, logger: silent, manifestPath: path.join(ctx, 'bundle', 'release.json'), builds,
    }).execute({ tag: TAG, commit: COMMIT, registry: `${registry.host}/acme` });
    if (!r.ok) throw new Error(`${r.error.code}: ${r.error.message}`);
    manifest = r.value.manifest;
    expect(Object.keys(manifest.images)).toHaveLength(13);
  });

  it('fetches: verifies the bundle and every image for the tag, unpacks the bundle, pulls the images', async () => {
    const verifier = new CosignVerifier(run, { kind: 'key', publicKeyFile: keys.publicKeyFile }, p('cosign-cache'), me());
    const r = await new FetchReleaseUseCase({ verifier, images: new DockerImages(run), releases, registry: `${registry.host}/acme` }).execute(TAG, { pullPhone: true });
    expect(r).toMatchObject({ ok: true, value: { manifest } });
    expect(existsSync(p('releases', TAG, 'deploy', 'postgres', 'init', '010-conversation.sql'))).toBe(true);
    await releases.writeState({ v: 1, current: { tag: TAG, bundleDigest: r.ok ? r.value.bundleDigest : '', installedAt: clock.wallNowIso(), phoneRelease: null }, previous: null, lastPruneAt: null });
  });

  it('refuses an unsigned bundle, and a signed bundle whose release.json names an unsigned image', async () => {
    const builder = new BuildxBuilder(run, ctx);
    const verifier = new CosignVerifier(run, { kind: 'key', publicKeyFile: keys.publicKeyFile }, p('cosign-cache'), me());
    const fetch = new FetchReleaseUseCase({ verifier, images: new DockerImages(run), releases, registry: `${registry.host}/acme` });
    writeFileSync(path.join(ctx, 'bundle', 'release.json'), JSON.stringify({ ...manifest, tag: 'jeeta2-0.0.2' }));
    const unsignedBundle = await builder.build(BUNDLE_IMAGE, builds.deploy, [`${registry.host}/acme/jeeta-v2-deploy:jeeta2-0.0.2`]);
    expect(unsignedBundle.ok).toBe(true);
    expect(await fetch.execute('jeeta2-0.0.2', { pullPhone: false })).toMatchObject({ ok: false, error: { code: 'SIGNATURE_INVALID' } });
    expect(existsSync(p('releases', 'jeeta2-0.0.2'))).toBe(false);
    writeFileSync(path.join(ctx, 'marker'), `${id}-unsigned`);
    const unsignedMail = await builder.build('mail', builds.mail, [`${registry.host}/acme/jeeta-v2-mail:unsigned`]);
    if (!unsignedMail.ok) throw new Error(unsignedMail.error.message);
    writeFileSync(path.join(ctx, 'bundle', 'release.json'), JSON.stringify({ ...manifest, tag: 'jeeta2-0.0.3', images: { ...manifest.images, mail: unsignedMail.value } }));
    const bundle = await builder.build(BUNDLE_IMAGE, builds.deploy, [`${registry.host}/acme/jeeta-v2-deploy:jeeta2-0.0.3`]);
    if (!bundle.ok) throw new Error(bundle.error.message);
    await new CosignSigner(run, { kind: 'key', keyFile: keys.keyFile, password: keys.password, user: me() }).sign(digestRef(`${registry.host}/acme`, BUNDLE_IMAGE, bundle.value));
    const before = run.lines.length;
    expect(await fetch.execute('jeeta2-0.0.3', { pullPhone: false })).toMatchObject({ ok: false, error: { code: 'SIGNATURE_INVALID' } });
    expect(run.lines.slice(before).filter((l) => l.startsWith('docker pull') && !l.includes('jeeta-v2-deploy'))).toEqual([]);
  });

  it('bootstraps the databases from the verified bundle, backs up, ships off-site, and the drill restores and holds the AI', async () => {
    await docker(['run', '-d', '--name', PG, ...labelArgs(), '--label', `com.docker.compose.project=${PROJECT}`, '--label', 'com.docker.compose.service=postgres',
      '-e', 'POSTGRES_PASSWORD=test-only-not-a-secret', '--health-cmd', 'pg_isready -h 127.0.0.1 -U postgres', '--health-interval', '1s', '--health-retries', '60', TEST_IMAGES.postgres]);
    for (let i = 0; i < 120 && (await docker(['inspect', '-f', '{{.State.Health.Status}}', PG])) !== 'healthy'; i++) await new Promise((r) => setTimeout(r, 1000));
    const compose = new DockerCompose(run, releases, { etc: p('etc'), natsKeys: p('keys'), natsConf: p('nats.conf'), work: p('work') }, PROJECT);
    const db = new DockerClusterDb(run, compose, releases);
    for (const svc of SERVICES) {
      expect(await db.bootstrap(TAG, svc, PW(svc))).toEqual({ ok: true, value: undefined });
      psql(`v2_${svc}`, `SET ROLE v2_${svc}; CREATE TABLE _prisma_migrations (migration_name text, finished_at timestamptz, rolled_back_at timestamptz); ` +
        "INSERT INTO _prisma_migrations VALUES ('20261002000000_baseline', now(), NULL); CREATE TABLE t (n int); INSERT INTO t SELECT generate_series(1, 10);");
    }
    psql('v2_conversation', `SET ROLE v2_conversation; CREATE TABLE settings ("tenantId" text PRIMARY KEY, "aiMode" text NOT NULL); INSERT INTO settings VALUES ('${DEFAULT_TENANT_ID}', 'ON'); ` +
      "CREATE TABLE erasure_log (id text PRIMARY KEY); INSERT INTO erasure_log VALUES ('01900000-0000-7000-8000-0000000000e1');");
    writeFileSync(p('conversation', 'database_url'), databaseUrl('conversation', PW('conversation'), 'compose'));
    writeFileSync(p('conversation', 'erasure-log.jsonl'), `${ERASED(1)}\n${ERASED(2)}\n`);
    const restic = new DockerRestic(run, { repositories: { data: p('data-repo'), erasure: p('erasure-repo') }, credentialsDir: p('cred'), cacheDir: p('cache'), localRepositories: true, user: me() });
    expect((await restic.init('data')).ok && (await restic.init('erasure')).ok).toBe(true);

    const backups = new BackupUseCases({ db, files, restic, packager: new TarAgePackager(run), jobs, releases, clock, logger: silent, paths: { staging: p('staging'), erasureLog: p('conversation', 'erasure-log.jsonl') }, ageRecipient: null });
    expect(await backups.physical()).toMatchObject({ ok: true });
    expect(await backups.offsite()).toEqual({ ok: true, counts: { uploaded: 1, bytes: expect.any(Number) as number } });
    expect(await backups.erasureLogShip()).toEqual({ ok: true, counts: { records: 2 } });

    const drill = await new DrillUseCase({
      restic, files, jobs, releases, clock, logger: silent,
      sandbox: new DockerDrillSandbox({ run, clock, sleeper: new RealSleeper(), workDir: p('drill'), provisionImage: () => Promise.resolve(digestRef(manifest.registry, 'nats-provision', manifest.images['nats-provision'])), restoreHoldUid: process.getuid?.() ?? 0,
        names: { network: `jeeta-v2-ops-chain-net-${id}`, volume: `jeeta-v2-ops-chain-vol-${id}`, container: `jeeta-v2-ops-chain-drill-${id}`, label: `jeeta-v2-ops-drill-test=${id}` } }),
      paths: { work: p('drill'), conversationDatabaseUrl: p('conversation', 'database_url'), erasureLog: p('conversation', 'erasure-log.jsonl') },
    }).execute();
    expect(drill).toMatchObject({ ok: true, counts: { databases: 5, erasureToReapply: 1 } });
    if (drill.ok) expect((drill.counts?.['rows'] ?? 0) >= 55).toBe(true);
    for (const job of ['backup-physical', 'backup-offsite', 'erasure-log-ship', 'restore-drill'] as const) {
      expect(HostJobStatusSchema.parse(JSON.parse(readFileSync(p('jobs', `${job}.json`), 'utf8')))).toMatchObject({ lastErrorCode: null });
    }
    expect(psql('v2_conversation', 'SELECT "aiMode" FROM settings')).toBe('ON');
    expect(await docker(['ps', '-aq', '--filter', `label=jeeta-v2-ops-drill-test=${id}`])).toBe('');
  });
});
```

- [ ] **Step 2: Run it**

Run: `pnpm --filter @jeeta/ops exec jest --config jest.ops.config.cjs test/ops/ops-chain.ops.spec.ts`
Expected: `Tests: 4 passed, 4 total` (two to four minutes; the first run pulls the registry, cosign, restic and
PostgreSQL images). Afterwards `docker ps -a --filter label=jeeta-v2-test=1` lists none of this suite's containers.

If the fourth test fails with `DISK_CRITICAL` in a status file, the developer machine is ≥ 95 % full: free space; never
lower the threshold.

- [ ] **Step 3: Commit**

```bash
cd ..
git add v2/deploy/ops/test/ops/ops-chain.ops.spec.ts
git commit -m "test(v2-deploy): release, verify, bootstrap, backup, off-site and drill end to end"
cd v2
```

---

### Task 22: The runbooks — machine setup, release and update, backup and restore, the daily look, incidents, dead letters

Spec §12.8 (the runbooks the operator needs: "kurulum, imzalı sürüm ve güncelleme, yedek ve geri yükleme tatbikatı,
halka başına kırmızıysa ne yap, ölü mektup"), §10.2, §10.5, §12.4; contracts §9 with R1–R9. They are written for the
operator at the machine and in the console, in English with the console's Turkish labels quoted. A unit test keeps them
true to the tool (every `jeeta-ops <command>` they name exists, `update.sh` is always the installed one) and free of any
address, number or key (spec §10.6), and it keeps `machine-setup.md` §11 "Before the first real customer message" (the three
KVKK duties of spec §10.4 (b) and §15.3 and the console's "KVKK beyanı", plan 09) in place. The runbooks of other plans are referenced, never copied: `console-access.md`
(plan 04), `phone-setup.md` (plan 05), `global-stop.md` (plan 07). The complete set (power-loss, clean-machine, key
rotation) is plan 14's.

**Files:**
- Create: `v2/docs/runbooks/machine-setup.md`, `v2/docs/runbooks/release-and-update.md`, `v2/docs/runbooks/backup-and-restore.md`, `v2/docs/runbooks/daily-check.md`, `v2/docs/runbooks/incident-response.md`, `v2/docs/runbooks/dead-letters.md`
- Test: `v2/deploy/ops/test/unit/runbooks.spec.ts`

**Interfaces:**
- Consumes: Task 17 — `USAGE`; Task 6 — `v2/docs/security/internet-facing-path.md` (A1–A14); Task 19 — `install-host.sh`, `update.sh`, the unit names; Task 20 — the release job; plan 03 — the check ids of contracts §8.11 and `GET /snapshot`; plan 04 — `console-access.md`; plan 05 — `phone-setup.md`, units `jeeta-phone`, `jeeta-adb`, `jeeta-appium`; plan 07 — `global-stop.md`, `restore-hold`.
- Produces: the six runbooks (`machine-setup.md` §11 is the KVKK go-live section plan 09's owner check 2 follows); the `jc` helper (`daily-check.md` §0) the other runbooks use.

- [ ] **Step 1: Write the failing test**

`v2/deploy/ops/test/unit/runbooks.spec.ts`:

```ts
// The day-to-day runbooks of plan 10 (spec §12.8) stay true to the tool: every `jeeta-ops <command>` they tell the
// operator to type exists, update.sh is always the installed one, and they hold no address, number or key (spec §10.6).
import { readFileSync } from 'node:fs';
import path from 'node:path';
import { USAGE } from '../../src/composition/cli';

const DOCS = path.join(__dirname, '..', '..', '..', '..', 'docs');
const RUNBOOKS = ['machine-setup', 'release-and-update', 'backup-and-restore', 'daily-check', 'incident-response', 'dead-letters'];
const read = (name: string): string => readFileSync(path.join(DOCS, 'runbooks', `${name}.md`), 'utf8');
const COMMANDS = new Set(USAGE.split('\n').slice(1).map((l) => l.trim().split(/\s+/)[0]).filter((w): w is string => w !== undefined && /^[a-z-]+$/.test(w)));

describe('runbooks', () => {
  it('the usage lists the commands the runbooks rely on', () => {
    expect([...COMMANDS].sort()).toEqual(['audit', 'backup', 'disk-budget', 'drill', 'env', 'fetch', 'release', 'restore', 'secrets', 'status', 'update']);
  });
  it.each(RUNBOOKS)('%s names only existing jeeta-ops commands and the installed update.sh', (name) => {
    const text = read(name);
    for (const m of text.matchAll(/jeeta-ops ([a-z-]+)/g)) expect(COMMANDS.has(m[1] ?? '')).toBe(true);
    const calls = [...text.matchAll(/\S*update\.sh\s+(?:jeeta2-|"\$TAG"|<)/g)].map((m) => m[0]);
    for (const call of calls) expect(call.startsWith('/opt/jeeta/bin/update.sh')).toBe(true);
  });
  it.each(RUNBOOKS)('%s carries no address, phone number or key material', (name) => {
    const text = read(name);
    expect(text.match(/[A-Za-z0-9._%+-]+@(?!example\.)[A-Za-z0-9-]+\.[A-Za-z]{2,}/g)).toBeNull();
    expect(text.match(/\+\d{10,15}/g)).toBeNull();
    expect(text.match(/\b(?:SU[A-Z2-7]{56}|AGE-SECRET-KEY-1[0-9A-Z]+|ghp_[A-Za-z0-9]{20,})\b/g)).toBeNull();
  });
  it('machine-setup gates the first real customer message on the three KVKK duties and the console declaration', () => {
    // Spec §7.3 "KVKK kapısı", §10.4 (b), §15.3: the standard contract, the Board notified within 5 business days, the
    // privacy notice (transfer abroad, backups ≤ 12 months), then Kurulum → "KVKK beyanı".
    const section = read('machine-setup').split(/^## /m).find((s) => s.startsWith('11. Before the first real customer message')) ?? '';
    expect(section).not.toBe('');
    for (const item of ['standard contract', 'within 5 business days', 'privacy notice', 'transfer abroad', '12 months', 'Kurulum → "KVKK beyanı"', 'Beyanı kaydet']) {
      expect(section).toContain(item);
    }
  });
  it('the security review exists and lists the machine audit lines', () => {
    const review = readFileSync(path.join(DOCS, 'security', 'internet-facing-path.md'), 'utf8');
    for (const id of ['A1', 'A2', 'A3', 'A4', 'A5', 'A6', 'A7', 'A8', 'A9', 'A10', 'A11', 'A12', 'A13', 'A14']) expect(review).toContain(id);
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run: `pnpm --filter @jeeta/ops exec jest --config jest.config.cjs test/unit/runbooks.spec.ts`
Expected: FAIL — `Tests: 13 failed, 2 passed, 15 total`, each with `ENOENT: no such file or directory, open
'…/v2/docs/runbooks/<name>.md'` (the test on `USAGE` and the one on the security review of Task 6 pass).

- [ ] **Step 3: Write the runbooks**

`v2/docs/runbooks/machine-setup.md`:

````markdown
# Runbook: set up the Jeeta v2 machine

Spec §12 (all), §10.2, §10.5, §12.4, T17, T18; contracts §9 with plan 10's R1–R8. Owner: the operator, at the machine,
with a second computer that stays **offline** for the backup key (§7). Every command runs as an administrator on the
machine unless the step says otherwise. Write the date and the result of every check into the deployment log.

## 0. Before you start

- The hardware of spec §12.2: an always-on Linux box with a TPM 2.0, a UPS that also powers the USB hub, the Android
  phone (plan 05), a power-switching USB hub.
- Accounts: GitHub (the repository), Cloudflare (Tunnel + Access, `docs/runbooks/console-access.md`), Tailscale, an
  S3-compatible bucket for the off-site backups (another provider than the machine's network), the alert channels of
  the monitor (Telegram, ntfy, an independent e-mail account, healthchecks.io).
- A password manager for: the LUKS passphrase, the restic repository password, the S3 keys.
- The first release: a `jeeta2-<version>` tag whose release job finished green (`docs/runbooks/release-and-update.md` §1).

## 1. Firmware

1. Power-on after AC loss: **on** (often "Restore on AC power loss: Power On").
2. TPM 2.0: enabled. Secure Boot: enabled.

## 2. Ubuntu Server 24.04 LTS

1. Install from the official ISO. Storage: "Use an entire disk" + "Set up this disk as an LVM group" + **"Encrypt the
   LVM group with LUKS"**; choose a long passphrase and put it in the password manager.
2. Profile: one administrator user (not `root`). Install **OpenSSH server**; no snaps.
3. After the first boot:
   ```bash
   sudo apt-get update && sudo apt-get -y full-upgrade
   sudo timedatectl set-timezone Europe/Istanbul && sudo timedatectl set-ntp true
   timedatectl show -p NTPSynchronized        # NTPSynchronized=yes (A12)
   sudo apt-get install -y unattended-upgrades && sudo dpkg-reconfigure -plow unattended-upgrades   # answer Yes (A9)
   ```

## 3. Unlock the disk with the TPM (spec §10.5)

```bash
lsblk -o NAME,TYPE,FSTYPE | grep crypto_LUKS          # the LUKS partition, e.g. nvme0n1p3
sudo apt-get install -y clevis clevis-tpm2 clevis-luks clevis-initramfs
sudo clevis luks bind -d /dev/<the LUKS partition> tpm2 '{"pcr_ids":"7"}'   # asks for the LUKS passphrase
sudo update-initramfs -u -k all
sudo reboot
```

Check: the machine boots to the login prompt **without** asking for the passphrase. `sudo jeeta-ops audit` later shows
A8 `PASS`. The passphrase still opens the disk if the TPM refuses (firmware update, Secure Boot change): keep it.

## 4. Network: no inbound port, SSH only over Tailscale (spec §12.4)

1. Tailscale from its apt repository:
   ```bash
   curl -fsSL https://pkgs.tailscale.com/stable/ubuntu/noble.noarmor.gpg | sudo tee /usr/share/keyrings/tailscale-archive-keyring.gpg >/dev/null
   curl -fsSL https://pkgs.tailscale.com/stable/ubuntu/noble.tailscale-keyring.list | sudo tee /etc/apt/sources.list.d/tailscale.list
   sudo apt-get update && sudo apt-get install -y tailscale && sudo tailscale up
   ```
   Approve the machine in the Tailscale admin console; turn key expiry **on**.
2. SSH keys only, no root login — `/etc/ssh/sshd_config.d/50-jeeta.conf`:
   ```text
   PasswordAuthentication no
   KbdInteractiveAuthentication no
   PermitRootLogin no
   PubkeyAuthentication yes
   ```
   `sudo systemctl reload ssh`, then confirm from another terminal that key login over Tailscale still works (A3).
3. Firewall:
   ```bash
   sudo ufw default deny incoming && sudo ufw default allow outgoing
   sudo ufw allow in on tailscale0 to any port 22 proto tcp
   sudo ufw enable && sudo ufw status verbose         # only "22/tcp on tailscale0 ALLOW IN Anywhere" (+ v6) (A2)
   ```

## 5. Docker, pinned and held (R8, R9)

```bash
sudo install -m 0755 -d /etc/apt/keyrings
sudo curl -fsSL https://download.docker.com/linux/ubuntu/gpg -o /etc/apt/keyrings/docker.asc
echo "deb [arch=amd64 signed-by=/etc/apt/keyrings/docker.asc] https://download.docker.com/linux/ubuntu noble stable" | sudo tee /etc/apt/sources.list.d/docker.list
sudo apt-get update
sudo apt-get install -y docker-ce=5:29.4.3-1~ubuntu.24.04~noble docker-ce-cli=5:29.4.3-1~ubuntu.24.04~noble \
  containerd.io=2.2.3-1~ubuntu.24.04~noble docker-buildx-plugin=0.34.0-1~ubuntu.24.04~noble docker-compose-plugin=5.1.3-1~ubuntu.24.04~noble
sudo apt-mark hold docker-ce docker-ce-cli containerd.io docker-buildx-plugin docker-compose-plugin     # A10
echo '{"log-driver":"json-file","log-opts":{"max-size":"20m","max-file":"5"},"live-restore":true}' | sudo tee /etc/docker/daemon.json
sudo systemctl restart docker && sudo systemctl is-enabled docker     # enabled (A4)
sudo apt-get install -y age                                          # the secret package (spec §10.2)
```

Never install a GitHub Actions runner on this machine (spec §12.5; A11).

## 6. The first release: verify, unpack, install the host tools

```bash
TAG=jeeta2-<version>
OWNER=<GitHub owner, lower case>
REPO=<owner>/<repo>
COSIGN=ghcr.io/sigstore/cosign/cosign:v3.1.3@sha256:9e5c2f2edc34351160407ca3416c61855bdf9403c3c5936e0f0be7fc261611b8
sudo docker run --rm -e HOME=/tmp "$COSIGN" verify \
  --certificate-identity "https://github.com/$REPO/.github/workflows/v2-ci.yml@refs/tags/$TAG" \
  --certificate-oidc-issuer https://token.actions.githubusercontent.com \
  --output json "ghcr.io/$OWNER/jeeta-v2-deploy:$TAG" > /tmp/jeeta-verify.json
DIGEST=$(sed -n 's/.*"docker-manifest-digest":"\(sha256:[0-9a-f]*\)".*/\1/p' /tmp/jeeta-verify.json | head -n 1)
echo "$DIGEST"                                                       # sha256:<64 hex>; empty = not verified: STOP
CID=$(sudo docker create "ghcr.io/$OWNER/jeeta-v2-deploy@$DIGEST" /nonexistent)
sudo docker cp "$CID:/bundle" /tmp/jeeta-bundle && sudo docker rm "$CID"
sudo /tmp/jeeta-bundle/deploy/host/install-host.sh --bundle /tmp/jeeta-bundle
```

Expected last line: `install-host: OK (node v24.21.0)`. It created the directories of R5 (with the owners the
containers need), the pinned Node in `/opt/jeeta/node`, `jeeta-ops` and `jeeta` in `/usr/local/sbin`,
`/opt/jeeta/bin/update.sh`, and enabled the backup timers (they report `NOT_CONFIGURED` until §8).

```bash
sudo install -m 0644 /tmp/jeeta-bundle/deploy/host/ops.env.example /etc/jeeta/ops/ops.env
sudoedit /etc/jeeta/ops/ops.env                     # JEETA_REGISTRY=ghcr.io/<owner>, JEETA_REPOSITORY=<owner>/<repo>
sudo jeeta-ops fetch "$TAG"                          # fetched jeeta2-…; every signature verified
```

## 7. Secrets and configuration (spec T18, §10.2)

1. The phone stack first, if this machine drives the phone: `docs/runbooks/phone-setup.md` §1–§3 (it creates the
   user `jeeta-phone`; skip its §4 — the next step writes those files).
2. Generate every machine secret and type in the owner's:
   ```bash
   sudo jeeta-ops secrets init --release "$TAG"
   sudo jeeta-ops secrets put auth/seed_operator_password   # type it, Enter, Ctrl-D (≥ 12 characters)
   sudo jeeta-ops secrets put agent/anthropic_api_key
   sudo jeeta-ops secrets put cloudflared/tunnel_token      # docs/runbooks/console-access.md §1
   sudo jeeta-ops secrets check                             # secrets OK
   ```
3. Env files:
   ```bash
   sudo jeeta-ops env init --release "$TAG"
   sudoedit /etc/jeeta/env/*.env
   grep -n '<' /etc/jeeta/env/*.env                         # must print nothing
   sudo jeeta-ops env check --release "$TAG"; echo $?        # 0
   ```
   The values only this machine has: `gateway.env` (console origin and Access, `console-access.md` §3),
   `monitor.env` (`MONITOR_CONSOLE_URL`, `MONITOR_PROBE_EMAIL_PROVIDER_CLASS`, `MONITOR_PROBE_EMAIL_DAILY_SEND_LIMIT`,
   `MONITOR_TIMESYNC_FLAG_FILE=/run/host-timesync/synchronized`), `auth-migrate.env` (`AUTH_SEED_OPERATOR_EMAIL`),
   `mail.env` (`MAIL_INTERNAL_ADDRESSES`: the operator's address), `agent.env` (`AGENT_MODEL`).
4. **Adopting a machine set up by hand for M1.** `secrets check` names what does not fit. A phone seed that is not
   `/etc/jeeta/nats/keys/phone.nk` cannot log in to the rendered `nats.conf`:
   `sudo install -o jeeta-phone -g jeeta-phone -m 0400 /etc/jeeta/nats/keys/phone.nk /etc/jeeta/phone/secrets/nats.nkey`.
   A phone database URL whose password is not 48 hex characters: move it aside
   (`sudo mv /etc/jeeta/phone/secrets/database-url /root/database-url.m1`), run `secrets init` again, and give the role
   the new password after the first install (§9) with
   `sudo sed -n "s#^postgresql://v2_phone:\([0-9a-f]*\)@.*#ALTER ROLE v2_phone PASSWORD '\1';#p" /etc/jeeta/phone/secrets/database-url | jc exec -T postgres psql -U postgres -q`
   (`jc`: `docs/runbooks/daily-check.md` §0), then `sudo systemctl restart jeeta-phone`.

## 8. Backups (spec §12.6, §10.2)

1. On the **offline** computer: `age-keygen -o jeeta-backup.key`. Print the key file on paper, store it with the
   password manager's emergency kit, and copy only the `# public key: age1…` value to the machine.
2. On the machine:
   ```bash
   sudo install -m 0600 /tmp/jeeta-bundle/deploy/host/backup.env.example /etc/jeeta/backup/backup.env
   sudoedit /etc/jeeta/backup/backup.env       # the two S3 paths (different prefixes) and the age recipient
   sudo jeeta-ops secrets put backup/restic-password        # ≥ 24 characters; ALSO into the password manager
   sudo jeeta-ops secrets put backup/s3-access-key-id
   sudo jeeta-ops secrets put backup/s3-secret-access-key
   sudo jeeta-ops backup init                               # data repository: created / erasure repository: created
   ```

## 9. First install

```bash
sudo /opt/jeeta/bin/update.sh "$TAG" --first-install
```

Expected: the last line of `jeeta-ops` starts `UPDATED jeeta2-…; restarted: monitor, auth, mail, conversation, agent,
gateway[, phone]; applied: …`, then `install-host: OK (node v24.21.0)`. On failure it rolled back and printed why; the log is `/var/log/jeeta/update-*-$TAG.log`.
Then: open the console through Cloudflare (`console-access.md` §4), log in, enrol TOTP, configure the alert channels.

## 10. Checks before calling the machine ready

```bash
sudo systemctl start jeeta-backup-physical jeeta-backup-logical jeeta-backup-offsite jeeta-erasure-log-ship
sudo jeeta-ops status            # every backup job "ok …", restore-drill "never run"
sudo systemctl start jeeta-restore-drill && sudo jeeta-ops status    # restore-drill "ok …" (about 10 minutes)
sudo jeeta-ops audit             # every line PASS, exit 0
sudo jeeta-ops disk-budget       # nothing OVER
sudo reboot                      # then: console green within minutes, `sudo jeeta-ops status` unchanged
```

`docs/security/internet-facing-path.md` §4 completes the security review.

## 11. Before the first real customer message (spec §7.3 "KVKK kapısı", §10.4 (b), §15.3)

Sending conversation content to the model provider is a transfer abroad under KVKK — for e-mail as much as for the
phone. Until all four items below are done, connect only the probe mailbox, or keep the business account's AI off: the
console refuses to switch it on with "Bu iş hesabında AI açılamaz: …" (`CONV_KVKK_NOT_CONFIRMED`). Probe accounts are
exempt (synthetic traffic only).

1. **The standard contract.** Sign the Board's (Kurul) standard contract with the model provider.
2. **The Board notification.** Notify the Board of the signed contract within 5 business days of signing.
3. **The privacy notice.** Publish the privacy notice (aydınlatma metni). It states the transfer abroad (conversation
   content goes to a model provider abroad) and that backups are kept at most 12 months (≤ 12 months, the retention
   of §8). Save its public link in Kurulum → "AI bildirimi ve aydınlatma bağlantısı".
4. **The console declaration.** Kurulum → "KVKK beyanı": read the three items, tick "Yukarıdaki üç işin tamamlandığını
   beyan ederim.", press "Beyanı kaydet". The card turns "Beyan girildi" and shows who and when; switching the business
   account's AI on now succeeds.

Write into the deployment log only the date of 1, the date of 2, the public link of 3 and the time the card shows for
4 — never the contract, the notification or any customer data.

## Removal

`jc down` stops the stack (data volumes stay; `jc`: `daily-check.md` §0). `sudo /opt/jeeta/current/deploy/host/uninstall-host.sh`
removes the host tools, wrappers, units and drop-ins and keeps releases, configuration, secrets and data;
`--purge` (only with the stack down) removes those too, except `/etc/jeeta/phone` (plan 05's
`uninstall-phone-host.sh --purge` owns it). The docker volumes `jeeta-v2_pg-data` and `jeeta-v2_nats-data` are
removed only by `docker volume rm` — after a final backup.
````

`v2/docs/runbooks/release-and-update.md`:

````markdown
# Runbook: release, update and migration rollback

Spec §12.5, §11.2, §13.3, T14; contracts §9.6 with plan 10's R1–R4. Owner: the operator.

## 1. Make a release (GitHub)

Rules: a release tag is `jeeta2-<major>.<minor>.<patch>[-<pre>]` and **never starts with `v`** — v1's production
deploy fires on any `v*.*.*` tag (spec §13.3). It goes on a commit that is already on `main`, after the `v2 CI` run of
that commit is green (its `emulator` lane included; on the tag the release job waits for every lane itself).

1. Once: repository settings → Rules → a tag ruleset for `jeeta2-*` (only the owner may create, nobody may update or
   delete). Settings → Actions → no self-hosted runner; default workflow permissions read-only.
2. From an up-to-date `main`: `git tag jeeta2-<version> && git push origin jeeta2-<version>`.
3. GitHub → Actions → workflow **v2 CI** for the tag: every lane runs (path filters do not apply to tags), then
   **release** builds, pushes and signs 14 images (13 + the deploy bundle). About an hour.
4. After the first release only: GitHub → Packages → each `jeeta-v2-*` package → Package settings → Change visibility
   → **Public** (the machine pulls without credentials; the images hold no secret).
5. If any lane fails, nothing is released: fix on `main`, then tag a **new** version (never move a tag).

## 2. Update the machine

```bash
sudo /opt/jeeta/bin/update.sh jeeta2-<version>
```

`update.sh` runs only when you run it. The work runs in the transient unit `jeeta-update.service`; your terminal only
follows its log, so a dropped SSH session or Ctrl-C stops the watching, never the update. To watch again:
`sudo tail -f "$(ls -t /var/log/jeeta/update-*.log | head -n 1)"`; `systemctl is-active jeeta-update` says whether it
still runs. In order, stopping at the first failure:

0. if an earlier update stopped half-way (power loss, a killed process), rolls that one back first and exits
   `UPDATE_ROLLED_BACK: UPDATE_INTERRUPTED: …` — run the same command again (`sudo jeeta-ops status` shows such an update
   on its `pending` line);
1. checks the tag; the active tag is a no-op (`ALREADY_ACTIVE`);
2. verifies the bundle's keyless signature for **exactly this tag**, unpacks it, verifies every image digest of its
   `release.json` the same way, then pulls — nothing on the machine changed before this point;
3. checks the env files against the release's templates, writes `images.yaml` and `compose.env`, checks the resolved
   compose configuration and the secret files;
4. starts PostgreSQL, re-runs the database bootstrap, renders and reloads `nats.conf` if it changed, runs `nats-provision`;
5. runs every migration as its own one-shot step (the monitor sees `migrate-<svc>`), the monitor's first;
6. restarts monitor, auth, mail, conversation, agent, gateway, then cloudflared, then the phone unit;
7. waits at most **180 s** for the monitor's snapshot to show every restarted service green on a new instance;
8. green → the release becomes current, the old one stays as the rollback target, the host tools of the new release
   are installed; not green → it **rolls back** (§3).

| Exit | Meaning |
|---|---|
| 0 | updated, or already active |
| 1 | refused before any change — the tag (`NOT_A_RELEASE_TAG`, `FIRES_V1_DEPLOY`, `ALREADY_INSTALLED`, `NOT_INSTALLED`), the signatures (`SIGNATURE_INVALID`, `SIGNATURE_MISMATCH`, `MANIFEST_MISMATCH`, `NO_MANIFEST`, `MANIFEST_INVALID`), the download (`PULL_FAILED`, `EXTRACT_FAILED`), the machine (`ENV_DRIFT`, `COMPOSE_INVALID`, `SECRETS_INVALID`) — or rolled back (`UPDATE_ROLLED_BACK: <cause>`, also `UPDATE_ROLLED_BACK: UPDATE_INTERRUPTED: …` for an earlier update that had stopped half-way) |
| 2 | usage, or another update is running (`jeeta-update.service` is active) |

The full output is in `/var/log/jeeta/update-<UTC time>-<tag>.log`. `ENV_DRIFT` names the keys the new release needs:
add them to `/etc/jeeta/env/<file>.env` and run the same command again.

During step 6 every restarted ring is red for a few seconds and the monitor itself restarts (60 s warm-up): a `P2`
"servis düştü" followed by "düzeldi" on Telegram is expected then. An alarm that is not followed by "düzeldi" within
3 minutes, or any `P1`, is not: `incident-response.md`.

## 3. Migration rollback (automatic)

On any failure after migrations started, `update.sh`: stops the services it restarted; runs the `down.sql` of exactly
the migrations this update applied, newest service first, with each service's migrate image
(`jeeta-migrate-down --steps N`); marks a migration that failed half-way as rolled back (`prisma migrate resolve
--rolled-back <name>` — PostgreSQL already undid its SQL, but Prisma's record of it would make every later update fail
with P3009); restores the previous `nats.conf`; starts the previous release's images and the phone release that ran
before; waits for green again. The output ends `UPDATE_ROLLED_BACK: <cause code>: <message>`; only when the rollback
itself had problems does ` | rollback: <problems>` follow — without that part the machine is back where it was.

A failed **phone** migration is the one the tool cannot mark (the phone's CLI has no `resolve`): the rollback names it
(`phone: the failed migration <name> stays recorded`). Mark it by hand before the next update:


```bash
sudo -u jeeta-phone sh -c 'set -a; . /etc/jeeta/phone/phone.env; set +a; cd /opt/jeeta-phone/releases/<tag> && PATH=/opt/jeeta-phone/node/bin:$PATH node_modules/.bin/prisma migrate resolve --rolled-back <name> --config prisma.config.ts'
```

(`phone.env` names the phone's `DATABASE_URL_FILE`, which the release's `prisma.config.ts` reads.)

A power loss in the middle of an update leaves its `pending` record in `/var/lib/jeeta/ops/state.json`; the next
`update.sh` — whatever tag you give it — rolls that update back first (§2 step 0).

**Rehearse it** on a quiet morning after a release that adds a migration:
`sudo /opt/jeeta/bin/update.sh jeeta2-<new> --rehearse-rollback` updates, then rolls back although green came. Expected
exit 1 with `UPDATE_ROLLED_BACK: REHEARSAL: rollback rehearsal requested` and no ` | rollback:` part; `sudo jeeta-ops
status` still shows the old release.

**When it refuses to roll a database back** (`the N newest applied migrations … are not this update's`, i.e. somebody
changed the history by hand): nothing was reverted on that database. Revert by hand, newest first, only the
migrations you know this update applied:

```bash
jc run --rm --no-deps <svc>-migrate node_modules/.bin/jeeta-migrate-down --migrations prisma/migrations --url-env DATABASE_URL --steps <n>
sudo -u jeeta-phone env JEETA_PHONE_RELEASE_DIR=/opt/jeeta-phone/releases/<tag> jeeta-phone migrate down --steps <n>   # the phone
```

(`jc`: `docs/runbooks/daily-check.md` §0.) Then `sudo /opt/jeeta/bin/update.sh <the previous tag>` is a no-op if it is
still current; otherwise it installs it again.

## 4. Rules for whoever writes a migration (spec §11.2 "Genişlet / daralt")

- Every migration ships `migration.sql` + `down.sql`; the CI lane `migration` proves up → down ×2 → up.
- A migration must keep the **previous** release working against the new schema: add columns and tables only; rename or
  drop only in a later release, after no code reads the old shape. Otherwise the rollback's "previous images" crash on
  the new schema.
- A seed is a migration pair too (fixed keys; the down deletes exactly those rows).
````

`v2/docs/runbooks/backup-and-restore.md`:

````markdown
# Runbook: backups, the restore drill and a restore

Spec §12.6, T19, §10.2, §10.4, §9.7; contracts §9.4 with plan 10's R6, R7. Owner: the operator. "Sınanmamış yedek,
yedek değildir": the monthly drill is what makes the backups real.

## 1. What runs, and where it goes

| Job (status file `/var/lib/jeeta/jobs/<job>.json`) | When | What |
|---|---|---|
| `backup-physical` | hourly, `:05` | `pg_basebackup` of the whole cluster (WAL included: the six databases belong to one instant) → staging |
| `backup-logical` | daily 02:35 | `pg_dump -Fc` of every `v2_*` database + the secret package (`/etc/jeeta` and the adb key, encrypted with **age** to the owner's offline key) → staging |
| `backup-offsite` | hourly, `:20` | every staged file → restic **data** repository, then deleted from staging; retention hourly 48 / daily 30 / monthly 12; a prune once a day after 03:00 UTC; fails when the newest off-site physical snapshot is older than 2 h |
| `erasure-log-ship` | on every change of the erasure log, and daily 03:50 | the erasure-log file → restic **erasure** repository, another path, never forgotten (spec §10.4) |
| `restore-drill` | monthly, the 1st at 04:30 | §3 |

Not backed up, on purpose: NATS streams (transient, 72 h), evidence files (30 days, never leave the machine).
Each job refuses to start at ≥ 95 % disk use (`DISK_CRITICAL`). The monitor reads every status file every 60 s
(`monitor.host-job:<job>`, P2) and alarms when a run failed or a periodic job is overdue.

`sudo jeeta-ops status` shows the last run of every job. Run one by hand: `sudo systemctl start jeeta-backup-physical`
(or `jeeta-backup-logical`, `jeeta-backup-offsite`, `jeeta-erasure-log-ship`, `jeeta-restore-drill`); its output is in
`journalctl -u <unit>`.

## 2. When a job fails

| `lastErrorCode` | Do |
|---|---|
| `NOT_CONFIGURED` | `/etc/jeeta/backup/backup.env` or a credential is missing: `docs/runbooks/machine-setup.md` §8 |
| `DISK_CRITICAL`, `DISK_LOW`, `STAGING_FULL` | `sudo jeeta-ops disk-budget`; free space; if staging is full the off-site job is failing — fix that first |
| `PG_UNREACHABLE`, `PG_BASEBACKUP_FAILED`, `PG_DUMP_FAILED` | `jc ps postgres`, `jc logs --tail 100 postgres` (`jc`: `daily-check.md` §0) |
| `SECRETS_BUNDLE_FAILED` | `age` missing or the recipient in `backup.env` is not an `age1…` key |
| `RESTIC_FAILED`, `OFFSITE_STALE` | `journalctl -u jeeta-backup-offsite -n 50`: network, S3 credentials, bucket quota |
| `ERASURE_LOG_UNREADABLE` | the copy was uploaded; a line of the erasure log does not parse: keep the file, open an incident |
| `DRILL_*` | §3 |
| `UNEXPECTED` | `journalctl -u <unit> -n 100` has the stack |

## 3. The monthly restore drill

`sudo systemctl start jeeta-restore-drill` (or wait for the timer) does, with nothing reachable from production:

1. takes the newest **off-site** physical snapshot (`DRILL_NO_SNAPSHOT` if none);
2. restores it into a throw-away PostgreSQL on an internal Docker network (`jeeta-v2-drill`);
3. checks every `v2_*` database has its migration history and that every table reads;
4. runs the active release's restore-hold step against that copy only and checks `aiMode = RESTORE_HOLD`;
5. counts the erasure-log records a real restore would re-apply (`erasureToReapply`);
6. checks 5 % of the repository's data, then removes everything it created.

Result: `sudo jeeta-ops status` → `restore-drill ok <time>`; the counts (`databases`, `tables`, `rows`, `restoreMs`,
`snapshotAgeMs`, `erasureToReapply`) are in `/var/lib/jeeta/jobs/restore-drill.json`. Write them into the deployment log.

## 4. Restore this machine from a backup

Use it only when the data is wrong or lost (not for a bad release: that is `release-and-update.md` §3).

```bash
sudo jeeta-ops restore --snapshot latest --confirm <the active jeeta2 tag>
```

It follows spec §12.6:

1. stops the phone unit and every container that could send, and PostgreSQL;
2. keeps the current data directory aside in `/var/lib/jeeta/backup/pre-restore/<time>.tar`, restores the snapshot's
   whole cluster, starts PostgreSQL, brings the schema forward with the migrate steps;
3. **before any service starts**, puts the AI on `RESTORE_HOLD` (if this step fails it stops with every sender down:
   run `jc run --rm conversation node dist/composition/cli.js restore-hold --reason "restore <date>"` by hand);
4. brings the erasure log back from its own repository if the machine lost it (the conversation service re-applies it
   at start, spec §10.4);
5. starts NATS, the services, the tunnel and the phone unit; mail re-reads its mailbox from the restored cursor, the
   phone re-observes, the reconcilers close the gap.

Then, in the console: every turn that arrived since the snapshot waits in "insan bekliyor" with `RESTORE_HOLD`. Answer
or dismiss them, then turn the AI on with step-up (Kurulum → AI kipi → AI'ı aç). Delete the `pre-restore` file once the
restored system is confirmed.

## 5. The machine is gone

1. A new machine: `machine-setup.md` §1–§6 (same release tag).
2. On the offline computer, with the restic password from the password manager and the S3 keys:
   ```bash
   export RESTIC_REPOSITORY=s3:https://<s3 endpoint>/<bucket>/jeeta-v2-data RESTIC_PASSWORD_FILE=<file with the password>
   export AWS_ACCESS_KEY_ID=<the S3 access key id> AWS_SECRET_ACCESS_KEY=<the S3 secret access key>
   restic snapshots --tag jeeta-secrets
   restic dump latest --tag jeeta-secrets /secrets.tar.age > secrets.tar.age
   age -d -i jeeta-backup.key secrets.tar.age > secrets.tar
   ```
   Copy `secrets.tar` to the new machine over Tailscale and unpack it as root: `sudo tar --numeric-owner -xpf secrets.tar -C /`
   (it restores `/etc/jeeta` with every owner and mode, and the adb key). Delete `secrets.tar` everywhere afterwards.
3. `sudo jeeta-ops secrets check` → `secrets OK`; `sudo /opt/jeeta/bin/update.sh <tag> --first-install`.
4. §4 of this runbook with `--snapshot latest`.

The quarterly clean-machine drill (spec §10.2) rehearses exactly this on another machine (plan 14).
````

`v2/docs/runbooks/daily-check.md`:

````markdown
# Runbook: the daily look (gündelik bakış)

Spec §12.8, §9.4, §9.7; plan 10. Owner: the operator, once a day and after every alarm. Five minutes when all is well.

## 0. One helper for compose commands

Every compose command on the machine goes through the active release's files (R4). Put this in the administrator's
`~/.bashrc`:

```bash
jc() { sudo docker compose -p jeeta-v2 --env-file /opt/jeeta/current/compose.env \
  --project-directory /opt/jeeta/current/deploy/compose \
  -f /opt/jeeta/current/deploy/compose/compose.yaml -f /opt/jeeta/current/images.yaml "$@"; }
```

`jc ps`, `jc logs --tail 100 mail`, `jc restart mail` — never `docker compose up` by hand for an update: that is
`update.sh` (`release-and-update.md`).

## 1. Every day

1. Console → **Canlı pano**: every ring green; grey (unknown) rings have a reason; no open incident you have not seen;
   "gönderimler durduruldu" and "AI devre dışı" only if you meant them. A stale board ("bağlantı koptu") is itself the
   first thing to fix: `incident-response.md` §1.
2. Console → **Konuşmalar** → "insan bekliyor": empty, or every entry seen.
3. On the machine:
   ```bash
   sudo jeeta-ops status         # current release; every host job "ok" and recent
   sudo jeeta-ops disk-budget    # nothing OVER; the last line under 80 %
   jc ps                         # every service "Up … (healthy)"; the one-shot steps "Exited (0)"
   systemctl is-active jeeta-phone jeeta-adb jeeta-appium    # active ×3 (phone machines)
   ```
4. Probes: the board's probe rows show a successful e-mail round trip younger than twice its cadence (20 or 60 min).

## 2. Every week

- `sudo jeeta-ops audit` → every line `PASS`.
- `journalctl -p warning --since -7d | tail -50`: nothing new and unexplained.
- `sudo jeeta-ops env check` → exit 0 (an env file edited by hand still fits the release).

## 3. Every month

- The 1st: `restore-drill` ran (`sudo jeeta-ops status`); copy its counts into the deployment log
  (`backup-and-restore.md` §3).
- Look at the phone (spec R5): not swollen, not hot; charging limited to 80 %.
- Read `docs/security/internet-facing-path.md` §4 once a quarter and do it.
````

`v2/docs/runbooks/incident-response.md`:

````markdown
# Runbook: incident response — "it is red, what do I do"

Spec §9.3–§9.5, §12.8 ("halka başına kırmızıysa ne yap"); contracts §8.11 check catalog. Owner: the operator. The alarm
names the check id and a console link; the incident page shows what self-healing already tried (spec §9.5 L4). Follow
the row of the check, top to bottom; stop when it is green. `jc` is the helper of `daily-check.md` §0. When nothing
here helps and customers may be affected: stop every send first (`docs/runbooks/global-stop.md`), then investigate.

## 1. The board itself

| Symptom | Do |
|---|---|
| Console unreachable from outside | `curl -s -o /dev/null -w '%{http_code}\n' http://127.0.0.1:4100/health/ready` on the machine: 200 → Cloudflare side (`console-access.md`); otherwise row `monitor.heartbeat:gateway` |
| Board "bağlantı koptu" | `jc ps gateway monitor`; `jc logs --tail 100 gateway`; the snapshot directly: `curl -s http://127.0.0.1:4160/snapshot \| head -c 300` |
| healthchecks.io says "monitor down", the board is fine | outbound network: `monitor.host-network`; the alert channel set-up in Kurulum |

## 2. Rings

| Check (alarm) | Meaning | Do |
|---|---|---|
| `monitor.heartbeat:<svc>` (P2), `monitor.service-down:<svc>` (P1 after 60 s) | no heartbeat from a service | `jc ps <svc>`; `jc logs --tail 200 <svc>`; a `ConfigError` names the env key to fix in `/etc/jeeta/env/<svc>.env`; then `jc restart <svc>`. Phone: `systemctl status jeeta-phone`, `journalctl -u jeeta-phone -n 200` |
| `monitor.crash-loop:<svc>` | > 1 restart in 5 min (P2), ≥ 3 in 10 min (P1) | the logs before each restart (`jc logs --since 15m <svc>`); a dependency down (next rows) or a bad release → `release-and-update.md` §3 with the previous tag |
| `monitor.nats`, `monitor.js-consumer` | NATS down, or a consumer stuck | `jc ps nats`; `jc logs --tail 100 nats`; `jc restart nats` (the services reconnect by themselves); a stuck consumer whose service is up: `jc restart <svc>` |
| `<svc>.db`, `monitor.tcp:postgres` | PostgreSQL unreachable | `jc ps postgres`; `jc logs --tail 100 postgres`; disk (`monitor.disk`) first |
| `monitor.disk` (≥ 80 % P2), `monitor.disk-critical` (≥ 90 % P1) | the one disk is filling | `sudo jeeta-ops disk-budget` names the item over budget; staging over budget → the off-site job is failing (`backup-and-restore.md` §2); never delete database files |
| `monitor.memory`, `monitor.host-temp` | host pressure | `top`, `docker stats --no-stream`; dust and airflow |
| `monitor.time-sync`, `<svc>.clock-step` | the clock jumped or is not synchronised | `timedatectl`; `sudo systemctl restart systemd-timesyncd`; TOTP and tokens depend on it |
| `monitor.host-job:<job>` | a backup, drill or migrate step failed or is overdue | `sudo jeeta-ops status`; the `lastErrorCode` row of `backup-and-restore.md` §2; `migrate-<svc>` → the last update's log in `/var/log/jeeta/` |
| `mail.imap-session:<id>`, `mail.smtp-reachable:<id>`, `mail.smtp-auth:<id>` | the mailbox cannot be read or written | Kurulum → posta kutuları: the health card says why; a credential rejected → a new app password from the provider, entered with "güncelle"; the monitor's self-healing (`recover-mailbox`, at most 3 an hour) already restarted the IMAP watcher — the incident page lists each try |
| `monitor.probe:*`, `monitor.probe-evidence:*` | the end-to-end round trip failed or is stale | the probe run's steps on the board name the hop; `PROBE_SIDE` is the probe account (gözetim kör), not the channel |
| `monitor.dlq`, `monitor.dlq-critical` | dead letters | `docs/runbooks/dead-letters.md` |
| `monitor.b5-unexplained`, `monitor.b5-overdue` | inbound turns without a reply and without a reason | console "insan bekliyor"; the agent's ring (`agent.llm`, `agent.attempts`) |
| `monitor.alert-channel`, `monitor.alerting` | an alert channel is broken | Kurulum → alarm kanalları → "dene"; until fixed, read the board twice a day |
| `phone.*`, `monitor.device-lost`, `monitor.device-unauthorized` | the phone | `docs/runbooks/phone-setup.md`; never approve a USB debugging dialog for another computer |

## 3. After the incident

Close it in the console with what you did; if a runbook row was missing or wrong, change the runbook in the same week.
````

`v2/docs/runbooks/dead-letters.md`:

````markdown
# Runbook: dead letters

Spec §6.3 ("Ölü mektup görünür ve yeniden sürülebilir"), §9.4; contracts §5.4, D68, D105, D237. Owner: the operator.

## What a dead letter is

An event a service could not process: its schema did not validate, its handler failed the same way every time, or it
ran out of its 20 deliveries. The consuming service writes a **metadata-only** record (stream, sequence, subject,
consumer, error code — never the message body) to `v2.sys.dlq.<service>`; the monitor keeps an index of the last 72 h
and alarms: **P1** when the event was an inbound message, a foreign echo or a send result; **P2** otherwise.

## What to do

1. Console → Canlı pano → **Ölü mektuplar**: each row shows the consumer, the error code and the handler's code
   (`detailCode`). The same list without the console: `curl -s http://127.0.0.1:4160/snapshot` → `dlq.recent`.
2. Read the cause before you redrive. A `SCHEMA_INVALID` or `PERMANENT` record after an update means the new release
   and an old event disagree: a redrive fails again — fix the release first (`release-and-update.md`). A
   `MAX_DELIVER` record usually means a dependency was down for a long time (`jc logs --since 2h <service>`).
3. When the cause is gone, press **"yeniden sür"** on the row. Redrive re-processes the original message from its source
   stream through the same handler; it never republishes. The answer is one of `REDRIVEN`, `ALREADY_PROCESSED` (it had
   been handled after all — nothing to do), `EXPIRED` (older than 72 h: the stream no longer has it), `NO_CONSUMER`,
   `FAILED` (the cause is still there).
4. `EXPIRED` for an inbound message: the channel's own ledger still holds the item, and its source-ledger reconciler
   forwards it again up to five times; after that the item closes `FORWARD_FAILED` with its own P1
   (`mail.inbound-forward`, `phone.inbound-forward`). Check the conversation in the console.

Never publish an event by hand and never edit a stream: the services own their subjects (spec §6.3).
````

- [ ] **Step 4: Run it and see it pass; the whole unit lane**

Run: `pnpm --filter @jeeta/ops exec jest --config jest.config.cjs test/unit/runbooks.spec.ts`
Expected: `Tests: 15 passed, 15 total`.

Run: `pnpm --filter @jeeta/ops test`
Expected: `Test Suites: 26 passed, 26 total` and `Tests: 165 passed, 165 total` (the 144 of Task 17, host-install 5, ci-workflow 1, runbooks 15).

- [ ] **Step 5: Commit**

```bash
cd ..
git add v2/docs/runbooks/machine-setup.md v2/docs/runbooks/release-and-update.md v2/docs/runbooks/backup-and-restore.md v2/docs/runbooks/daily-check.md v2/docs/runbooks/incident-response.md v2/docs/runbooks/dead-letters.md v2/deploy/ops/test/unit/runbooks.spec.ts
git commit -m "docs(v2-ops): machine setup, release and update, backup and restore, daily look, incident and dead-letter runbooks"
cd v2
```

---

### Task 23: Verification — every gate from a clean checkout, then the owner's checks on GitHub and on the machine

**Files:** none (verification only).

**Interfaces:**
- Consumes: everything above.
- Produces: the evidence for the pull request; the owner's deployment-log entries.

- [ ] **Step 1: Start from a clean checkout of the branch**

Everything is committed; the gates run in a fresh worktree of `HEAD`, so nothing ignored or generated in the working
copy (`dist/`, the Prisma clients, `node_modules`, a stray `deploy/bundle/release.json`) can make them pass.

```bash
git status --short | head -1
git worktree add --detach /tmp/jeeta-v2-10-verify HEAD
cd /tmp/jeeta-v2-10-verify/v2
pnpm install --frozen-lockfile
grep -c minimumReleaseAgeExclude pnpm-workspace.yaml
```

Expected: `git status` prints nothing (commit first if it does); `git worktree add` prints `HEAD is now at <sha> …`; the
install ends with `Done in`; the `grep` prints `0`. Steps 2–5 run in `/tmp/jeeta-v2-10-verify/v2`.

- [ ] **Step 2: Run every gate**

```bash
pnpm check:catalog
pnpm generate
pnpm contracts:check
pnpm build
pnpm typecheck
pnpm lint
pnpm arch
pnpm arch:test
pnpm test
pnpm --filter @jeeta/ops test
```

Expected:
- every command exits 0 (`contracts:check` too: this plan adds no block under `libs/contracts/src`);
- the last one shows `Test Suites: 26 passed, 26 total` and `Tests: 165 passed, 165 total`.

- [ ] **Step 3: Run the `ops` lane against Docker**

Needs Docker with buildx, `age` on the PATH, network access to Docker Hub, GHCR and nodejs.org, and disk use below 95 %.

```bash
docker version --format '{{.Server.Version}}' && docker buildx version && age --version
pnpm --filter @jeeta/ops test:ops
```

Expected: `Test Suites: 8 passed, 8 total` and `Tests: 22 passed, 22 total` — docker 4, restic 4, signing 2, tar-age 2,
pg-volumes 3, install-host 1, images 2, ops-chain 4 (about 20 minutes; the images suite builds the real bundle and phone
images from this checkout).

- [ ] **Step 4: The workflow and the units**

Run Task 20 Step 1's check (from `/tmp/jeeta-v2-10-verify`) and its `actionlint` command, then Task 19 Step 4's
`systemd-analyze verify` command (from `/tmp/jeeta-v2-10-verify/v2`).

Expected: `jobs: typecheck-lint architecture unit contract migration compose-smoke console emulator ops release`,
`jeeta2 tags trigger: true`, `release needs every other job: true`; `exit 0` from `actionlint`; `exit 0` with no output
from `systemd-analyze`.

- [ ] **Step 5: Check the history, the public-repository rules and the leftovers**

```bash
git log --format=%B main..HEAD | grep -ciE 'co-authored-by|noreply@anthropic\.com|generated with' || true
git log --format='%an <%ae>' main..HEAD | sort -u
git diff --stat main..HEAD -- ../backend ../frontend ../desktop ../docker-compose.yml ../.github/workflows/ci.yml ../.github/workflows/deploy.yml ../.github/workflows/cutover.yml ../.github/workflows/release-desktop.yml | tail -1
git diff --name-only main..HEAD -- .. | grep -v '^v2/' | sort -u
git diff main..HEAD | grep -cE 'AGE-SECRET-KEY-1[0-9A-Z]{10}|ghp_[A-Za-z0-9]{20}|-----BEGIN [A-Z ]*PRIVATE KEY-----' || true
git ls-files deploy/bundle/release.json | wc -l
docker ps -a --filter label=jeeta-v2-test=1 -q | head -1
```

Expected:
- the first command prints `0`;
- the authors are the owner only;
- the v1 diff is empty;
- the only path outside `v2/` is `.github/workflows/v2-ci.yml`;
- `0` key material in the diff, and `release.json` is not tracked (`0`);
- no test container is left over.

Then remove the verification worktree (the commands work from any directory):

```bash
MAIN_GIT=$(git -C /tmp/jeeta-v2-10-verify rev-parse --path-format=absolute --git-common-dir)
git --git-dir="$MAIN_GIT" worktree remove --force /tmp/jeeta-v2-10-verify
git --git-dir="$MAIN_GIT" worktree list | grep -c jeeta-v2-10-verify
```

Expected: the last command prints `0`.

- [ ] **Step 6: The owner's checks (manual; what the tests cannot reach)**

The tests prove the tool against stand-ins: a throw-away cosign key instead of GitHub's keyless identity, a loopback
registry instead of GHCR, local restic repositories instead of S3, a container instead of the machine. These checks
are the owner's, after the pull request is merged; each result goes into the deployment log (dates, tags, counts —
never a key, an address or a bucket name).

1. **GitHub settings** (`release-and-update.md` §1 step 1): a tag ruleset for `jeeta2-*` (only the owner creates; no
   update, no deletion); Actions → no self-hosted runner; default workflow permissions read-only.
   Expected: the ruleset is Active, targets `jeeta2-*`, restricts creations, updates and deletions, and lists only the
   owner under bypass; `git push origin :refs/tags/jeeta2-0.1.0-rc.1` (after check 2) is refused.
2. **The first release**: `git tag jeeta2-0.1.0-rc.1 && git push origin jeeta2-0.1.0-rc.1` on a `main` commit whose
   `v2 CI` run is green.
   Expected: the tag's `v2 CI` run shows every lane green, then `release` green; GitHub → Packages lists the 14
   `jeeta-v2-*` packages, each with the tag `jeeta2-0.1.0-rc.1` and the commit's SHA.
3. **The packages public and the signature exact**: set each package's visibility to Public; then, from a computer
   without GHCR credentials, run the verify of `machine-setup.md` §6 for `TAG=jeeta2-0.1.0-rc.1`.
   Expected: a `sha256:<64 hex>` digest. The same command with `--certificate-identity` naming
   `refs/tags/jeeta2-0.1.0-rc.0` fails with `no matching signatures` (R3: a signature counts only for its own tag).
4. **The machine from nothing**: `machine-setup.md` §0–§10 (its §11, the KVKK duties and "KVKK beyanı", is done before the
   first real customer message — plan 09's owner check 2 — not for this rehearsal release).
   Expected: `install-host: OK (node v24.21.0)`; `secrets OK`; `env check` exit 0; `UPDATED jeeta2-0.1.0-rc.1; restarted: …`;
   every `jeeta-ops audit` line `PASS`; `disk-budget` nothing `OVER`; every backup job `ok`, `restore-drill ok` with
   `databases` equal to the number of `v2_*` databases (6 with the phone) in `/var/lib/jeeta/jobs/restore-drill.json`; after the reboot, the console green without
   typing the LUKS passphrase.
5. **Refusals change nothing**: `sudo /opt/jeeta/bin/update.sh v2.0.0` → exit 2; `sudo /opt/jeeta/bin/update.sh
   jeeta2-9.9.9` (no such release) → exit 1 with `SIGNATURE_INVALID`; after each, `sudo jeeta-ops status` is unchanged.
6. **An update and its rollback**: tag `jeeta2-0.1.0-rc.2` on a later green `main` commit (ideally one that adds a
   migration); after its release job, `sudo /opt/jeeta/bin/update.sh jeeta2-0.1.0-rc.2 --rehearse-rollback`.
   Expected: exit 1, `UPDATE_ROLLED_BACK: REHEARSAL: rollback rehearsal requested` with no ` | rollback:` part;
   `status` still `current jeeta2-0.1.0-rc.1`; every database's `_prisma_migrations` row count as before.
   Then — before go-live only — an interrupted update: start `sudo /opt/jeeta/bin/update.sh jeeta2-0.1.0-rc.2` and, once
   the log shows the migrate steps, `sudo systemctl kill --signal=KILL jeeta-update.service` from a second SSH window.
   Expected: `sudo jeeta-ops status` shows a `pending … stopped half-way` line; the next
   `sudo /opt/jeeta/bin/update.sh jeeta2-0.1.0-rc.2` exits 1 with `UPDATE_ROLLED_BACK: UPDATE_INTERRUPTED:`, `status` is
   back to `current jeeta2-0.1.0-rc.1` with no `pending` line and the `_prisma_migrations` counts are those of before.
   Last, `sudo /opt/jeeta/bin/update.sh jeeta2-0.1.0-rc.2` once more, and close that SSH window while the log shows the
   restarts; reconnect: `systemctl is-active jeeta-update` turns `inactive` by itself, the newest
   `/var/log/jeeta/update-*.log` ends `UPDATED jeeta2-0.1.0-rc.2; …` and `install-host: OK`, and `status` shows
   `current jeeta2-0.1.0-rc.2`, `previous jeeta2-0.1.0-rc.1`.
7. **The monitor sees the host jobs**: `sudo systemctl stop jeeta-backup-offsite.timer` for 2½ hours.
   Expected: the board shows `monitor.host-job:backup-offsite` overdue (P2) and an alert arrives; after `sudo systemctl
   start jeeta-backup-offsite.timer` and the next run, it is green again.
8. **The backups open off the machine**: on the offline computer, `backup-and-restore.md` §5 step 2.
   Expected: `restic snapshots --tag jeeta-secrets` lists the daily packages; `age -d` produces a `secrets.tar` whose
   listing (`tar -tvf secrets.tar | head`) shows `etc/jeeta/…` with owners and modes. Delete `secrets.tar` afterwards.
9. **A restore rehearsal — only before go-live, while the machine holds no customer data**:
   `sudo jeeta-ops restore --snapshot latest --confirm jeeta2-0.1.0-rc.2`.
   Expected: exit 0; the console shows AI mode `RESTORE_HOLD` before any reply could go out; enabling the AI asks for
   step-up; `sudo jeeta-ops status` and the board are green afterwards.
10. **The security review**: `docs/security/internet-facing-path.md` §4, every line.
    Expected: every control's evidence recorded; any finding opened as an incident.

**What this plan deliberately does not do:**
- **The power-loss drill, the quarterly clean-machine drill, the 72-hour soak, key rotation and re-wrapping, alert
  tuning and the complete runbook set** — plan 14 (spec §10.2, §12.6, §12.8). This plan's runbooks are the day-to-day
  ones; `backup-and-restore.md` §5 is what the clean-machine drill rehearses.
- **The phone host install** (`jeeta-phone` user, adb and Appium units, the udev rule) — plan 05's
  `install-phone-host.sh`; `update.sh` only unpacks the phone image, migrates and restarts `jeeta-phone.service` (R11).
- **The Cloudflare tunnel and Access policy** — plan 04's `console-access.md`; this plan only stores the tunnel token
  and audits that the gateway refuses a request without the Access assertion (A6).
- **The compose smoke of the whole stack** — plan 09 (lane `compose-smoke`); the release job waits for it.
- **The S3 bucket, its credentials, the owner's age key and the KVKK records** — owner's tasks outside the repository;
  the runbooks say where each value goes, never what it is.
- **A timer for `update.sh`** — never: it runs only when the operator runs it (spec §12.5).
