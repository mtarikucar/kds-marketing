# Jeeta v2 Operations Baseline (10) Implementation Plan (part 1 of 2)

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

## Contract additions

Each entry is in the form it takes in `docs/v2/contracts.md`; none renames or removes anything there. Nothing here is a block under `v2/libs/contracts/src/`, so `pnpm contracts:check` stays green; the document's owner merges them.

**R1 — §9.6 "Images": the deploy bundle.** Add the bullet: "**Deploy bundle.** `ghcr.io/<owner>/jeeta-v2-deploy` (target `bundle` of `v2/deploy/bundle/Dockerfile`, `FROM scratch`, never run) carries one directory `/bundle`: `release.json` (R2), `deploy/{compose,postgres,host,systemd}/**`, `deploy/env/*.env.example`, `docs/{runbooks,security}/**`, and the host tools `tools/ops` (`pnpm --filter @jeeta/ops --prod deploy`) and `tools/jeeta` (`pnpm --filter @jeeta/jeeta-cli --prod deploy`). It is tagged `:jeeta2-<version>` and `:<git-sha>` and signed like every image. `update.sh` resolves a release tag **only** through the bundle: the bundle's tag is verified, then every digest its `release.json` names is verified by digest. Releases unpack to `/opt/jeeta/releases/<tag>/`; `/opt/jeeta/current` points at the active one."

**R2 — §9.6: `release.json`.** "Written by the release job after every image was pushed, at `v2/deploy/bundle/release.json` (never committed): `{ v: 1, tag: <jeeta2-…>, commit: <40 hex>, createdAt: <ISO>, registry: 'ghcr.io/<owner lower case>', images: { auth, auth-migrate, mail, mail-migrate, conversation, conversation-migrate, agent, agent-migrate, monitor, monitor-migrate, gateway, phone, nats-provision: 'sha256:<64 hex>' } }` — exactly these thirteen keys (`ReleaseManifestSchema`, `v2/deploy/ops/src/domain/release.ts`). The gateway has no migrate image; the phone image is unpacked on the host."

**R3 — §9.6 "Verification": the identity is the exact tag.** Replace the `cosign verify --certificate-identity-regexp '…jeeta2-[0-9A-Za-z.+-]+$'` line with: "`cosign verify --certificate-identity https://github.com/<owner>/<repo>/.github/workflows/v2-ci.yml@refs/tags/<tag> --certificate-oidc-issuer https://token.actions.githubusercontent.com --output json <ref>`, with `<tag>` the one being installed, run from `ghcr.io/sigstore/cosign/cosign:v3.1.3@sha256:9e5c2f2edc34351160407ca3416c61855bdf9403c3c5936e0f0be7fc261611b8`; the signed `critical.image.docker-manifest-digest` must equal the digest of `release.json`." (The regexp accepts every `jeeta2-*` tag, so an older signed image could be installed under a newer tag's name; the exact identity closes that and still satisfies spec §12.5.)

**R4 — §9.5: how digests reach compose.** Add: "The committed `compose.yaml` keeps the `ghcr.io/<owner>/jeeta-v2-<svc>[-migrate]@sha256:<digest>` placeholders. `update.sh` writes `/opt/jeeta/releases/<tag>/images.yaml`, a second compose file whose only content is `services.<svc>.image: <registry>/jeeta-v2-<svc>@<digest>` for the twelve compose images of `release.json`, and passes `JEETA_IMAGE_<NAME>` (upper case, `-` → `_`) for every one of them, so a file that names an image through a variable (01b's `nats-provision`) resolves too; the same values (and `JEETA_ETC=/etc/jeeta`) are written to `/opt/jeeta/releases/<tag>/compose.env`, the `--env-file` an operator passes to `docker compose` by hand. Every compose call on the machine is `docker compose -p jeeta-v2 --project-directory <release>/deploy/compose -f <release>/deploy/compose/compose.yaml -f <release>/images.yaml` with `JEETA_ETC=/etc/jeeta`; the env files `<release>/deploy/env/<name>.env` are symlinks to `/etc/jeeta/env/<name>.env`."

**R5 — §9.3: host layout of the operations tool.** Add rows:

| What | Path | Owner / mode |
|---|---|---|
| Host Node for the host tools | `/opt/jeeta/node/` (24.21.0, SHA-256 pinned) | root / 0755 |
| Host tools of the active release | `/opt/jeeta/tools/{ops,jeeta}/`; wrappers `/usr/local/sbin/jeeta-ops`, `/usr/local/sbin/jeeta`; `/opt/jeeta/bin/update.sh` | root / 0755 |
| Releases | `/opt/jeeta/releases/<tag>/` (the unpacked bundle + `images.yaml` + `compose.env`), `/opt/jeeta/current` → the active one; the current and the previous release are kept | root / 0755 |
| Operations config | `/etc/jeeta/ops/ops.env` (`JEETA_REGISTRY`, `JEETA_REPOSITORY`), `/etc/jeeta/env/<name>.env` (one per `deploy/env/<name>.env.example`) | root / 0644 |
| Backup config and credentials | `/etc/jeeta/backup/backup.env` (0600: `RESTIC_REPOSITORY`, `RESTIC_ERASURE_REPOSITORY`, `JEETA_BACKUP_AGE_RECIPIENT`), `/etc/jeeta/backup/{restic-password,s3-access-key-id,s3-secret-access-key}` (0400) | root / dir 0700 |
| NATS keys | `/etc/jeeta/nats/keys/<user>.nk` + `public-keys.json` (made by the release's `nats-provision` image `keygen`), `/etc/jeeta/nats/nats.conf` (0644, public keys only) | root / dir 0700 |
| Operations state | `/var/lib/jeeta/ops/state.json` (current and previous release, last prune, and — only while an update is changing the machine — the `pending` record of that update: tag, the migrations each database had before, whether `nats.conf` changed and the restarts began, the phone release that ran before; the next `jeeta-ops update` rolls a left-over `pending` back before anything else, error `UPDATE_INTERRUPTED`), `/var/lib/jeeta/ops/sigstore/` (cosign's cache, owner 65532) | root / 0700 |
| Backups | `/var/lib/jeeta/backup/{staging/{physical,logical,secrets},drill,pre-restore,restic-cache}` | root / 0700 |
| Bind mounts the services own | `/var/lib/jeeta/conversation` (10140, 0750), `/var/lib/jeeta-monitor` (10160, 0700), `/var/lib/jeeta/jobs` (root:`jeeta-jobs`, 0775) | as given |
| Update runs and logs | `update.sh` runs the update in the transient unit `jeeta-update.service` (`systemd-run --wait --collect`; one at a time; a dropped SSH session or Ctrl-C stops only the watching) and follows `/var/log/jeeta/update-<UTC stamp>-<tag>.log` | root / 0640 |

**R6 — §9.4: the host jobs' error codes.** Add after `HostJobStatusSchema`: "`lastErrorCode` takes one of `HOST_JOB_ERROR_CODES` (`v2/deploy/ops/src/domain/host-job.ts`): `DISK_CRITICAL`, `DISK_LOW`, `STAGING_FULL`, `PG_UNREACHABLE`, `PG_BASEBACKUP_FAILED`, `PG_DUMP_FAILED`, `SECRETS_BUNDLE_FAILED`, `RESTIC_FAILED`, `OFFSITE_STALE`, `ERASURE_LOG_UNREADABLE`, `DRILL_NO_SNAPSHOT`, `DRILL_RESTORE_FAILED`, `DRILL_VERIFY_FAILED`, `DRILL_RESTORE_HOLD_FAILED`, `MIGRATE_FAILED`, `PROVISION_FAILED`, `NOT_CONFIGURED`, `UNEXPECTED`. Writers: systemd units `jeeta-backup-physical` (hourly, `*:05`), `jeeta-backup-offsite` (hourly, `*:20`), `jeeta-backup-logical` (daily 02:35), `jeeta-restore-drill` (monthly, the 1st at 04:30), `jeeta-erasure-log-ship` (a path unit on `CONV_ERASURE_LOG_FILE` plus a daily 03:50 backstop); `update.sh` writes `migrate-<svc>` and `nats-provision`."

**R7 — §12.6 / §9.4: the restic layout.** "restic 0.19.1 (`restic/restic:0.19.1@sha256:136600b6ff6843d61d355f7f71f460a166429f35de6fd11b568fece3c9a4d510`) runs in a container with the credentials mounted read-only from `/etc/jeeta/backup` (never as `-e` values), every call with `--retry-lock 30m` (the drill's `check` and the daily `--prune` take an exclusive lock that an hourly upload may hold at the same moment). Two repositories: **data** (`RESTIC_REPOSITORY`) with tags `jeeta-physical` (file `physical.tar` = `pg_basebackup -D - -Ft -X fetch`), `jeeta-logical` (`logical.tar` = one `pg_dump -Fc` per `v2_*` database) and `jeeta-secrets` (`secrets.tar.age`); and **erasure** (`RESTIC_ERASURE_REPOSITORY`, another path) with tag `jeeta-erasure-log` (`erasure-log.jsonl`), never forgotten. Host name `jeeta-v2`. Retention on the data repository: physical and logical `--keep-hourly 48 --keep-daily 30 --keep-monthly 12`, secrets `--keep-last 10 --keep-monthly 12`, `--group-by host,tags`; `--prune` once per UTC day at the first off-site run at or after 03:00 UTC. The drill checks `--read-data-subset=5%`."

**R8 — §9.7: the machine's own log limits.** "`/etc/docker/daemon.json` = `{"log-driver":"json-file","log-opts":{"max-size":"20m","max-file":"5"},"live-restore":true}` (the compose file sets the same per service); journald `/etc/systemd/journald.conf.d/50-jeeta.conf` = `[Journal]` `SystemMaxUse=1G`. `jeeta-ops disk-budget` prints usage against: container logs 100 MiB per container, JetStream 5 GiB, evidence 10 GiB, backup staging 8 GiB, journal 1 GiB, restic cache 2 GiB, PostgreSQL uncapped."

**R9 — §11.2 (a) "Docker images": the operations pins.** Add rows:

| Image tag | Digest | What it gave |
|---|---|---|
| `restic/restic:0.19.1` | `sha256:136600b6ff6843d61d355f7f71f460a166429f35de6fd11b568fece3c9a4d510` | `restic 0.19.1 compiled with go1.26.4 on linux/amd64`; `cat config` exits 10 on a missing repository; `backup --stdin --json` prints a `summary` line with `snapshot_id` |
| `ghcr.io/sigstore/cosign/cosign:v3.1.3` | `sha256:9e5c2f2edc34351160407ca3416c61855bdf9403c3c5936e0f0be7fc261611b8` | cosign v3.1.3 (user 65532); `verify --output json` → `[{critical:{image:{"docker-manifest-digest"}}}]`; key-mode signing for tests needs `--use-signing-config=false --tlog-upload=false` |
| `registry:3.1.2` | `sha256:ddf754342cfc8acc51a56d5d0ab6af06826461864460636d8bd5c546dab2a7b8` | distribution 3.1.2, plain HTTP on loopback — contract tests of the release chain only |

and to §11.1: "The host's packages are pinned by version: `docker-ce=5:29.4.3-1~ubuntu.24.04~noble`, `docker-ce-cli=5:29.4.3-1~ubuntu.24.04~noble`, `containerd.io=2.2.3-1~ubuntu.24.04~noble`, `docker-buildx-plugin=0.34.0-1~ubuntu.24.04~noble`, `docker-compose-plugin=5.1.3-1~ubuntu.24.04~noble` (then `apt-mark hold`), `age` 1.1.1 from Ubuntu noble; the CI release job uses `sigstore/cosign-installer@v4.1.2` with `cosign-release: v3.1.3`."

**R10 — §9.3 / §3.9: the package `@jeeta/ops`.** Add the row `| Operations tool | deploy/ops/** (@jeeta/ops, private, bin jeeta-ops) | src/{domain,application,adapters,composition}; node:child_process only in src/adapters/process.ts; scripts test (unit lane) and test:ops (lane ops) |`, and `pnpm-workspace.yaml` gains `deploy/ops`.

**R11 — §9.6: the phone image.** "`ghcr.io/<owner>/jeeta-v2-phone` is target `release` of `v2/services/phone/Dockerfile`: `FROM scratch`, one directory `/app` = `pnpm --filter @jeeta/phone --prod deploy` (with `dist/composition/{main,cli}.js`, `prisma/migrations`, `prisma.config.ts`, the Prisma CLI and `jeeta-migrate-down`, built on Debian with OpenSSL 3). `update.sh` unpacks `/app` into `/opt/jeeta-phone/releases/<tag>/` (root, read-only), runs `jeeta-phone migrate up` with `JEETA_PHONE_RELEASE_DIR`, switches `/opt/jeeta-phone/current` and restarts `jeeta-phone.service` after every container is up; plan 05's `install-phone-release.sh` stays the M1 stand-in."

**R12 — §13.3 / X14: two jobs of `.github/workflows/v2-ci.yml`.** "`ops` (every push and pull request touching `v2/**`): installs `age`, runs `pnpm build` and `pnpm --filter @jeeta/ops test:ops` against Docker (restic, cosign, a loopback registry, PostgreSQL, the bundle and phone images, the host install cycle). `release` (only on a pushed tag `jeeta2-*`; `on.push.tags: ['jeeta2-*']`, path filters are not evaluated for tags): `needs` every other job of the workflow (pinned by the unit test `v2/deploy/ops/test/unit/ci-workflow.spec.ts`: a plan that adds a lane adds it to `needs`), permissions `contents: read`, `packages: write`, `id-token: write`, checkout with full history, `docker login ghcr.io` with `GITHUB_TOKEN`, cosign v3.1.3, then `node deploy/ops/dist/composition/cli.js release --tag <tag> --commit <sha> --registry ghcr.io/<owner lower case> --repo-dir <workspace> --source-url https://github.com/<owner>/<repo>`."

**Spec/contract disagreements recorded for the owner (the spec wins; no code waits on them):** contracts §9.6's identity regexp is looser than spec §12.5's "imzalayan kimliği doğrular" for one tag (R3); plan 01b's infrastructure entries read host paths from `${JEETA_ETC:-/etc/jeeta}` while the service plans write `/etc/jeeta/…` literally — on the machine both are `/etc/jeeta`, which is what this plan sets; neither spec §12.5 nor contracts §9.6 says what happens to an update that a power loss or a dropped SSH session interrupts — this plan runs it in a transient unit and rolls a left-over `pending` record back on the next run (R5); contracts §3.4's `jeeta-migrate-down` cannot clear the row a failed `prisma migrate deploy` leaves (P3009 blocks every later deploy) — this plan marks it with `prisma migrate resolve --rolled-back` through each migrate image, and plan 05's `jeeta-phone migrate` has no `resolve`, so a failed phone migration is a manual runbook step.

---

## File map

| File | Responsibility |
|---|---|
| `v2/deploy/ops/{package.json,tsconfig.json,tsconfig.build.json,jest.config.cjs,jest.ops.config.cjs}` | the private package `@jeeta/ops`, bin `jeeta-ops`; scripts `test`, `test:ops` (Task 1) |
| `v2/pnpm-workspace.yaml`, `v2/tsconfig.json`, `v2/tsconfig.build.json`, `v2/tools/check-catalog.cjs`, `v2/eslint.config.mjs` | register `deploy/ops`; the core-layer lint block of the host tool (Task 1) |
| `v2/deploy/ops/src/domain/release.ts`, `ops-state.ts` | release tags and the v1 tag trap, `release.json`, image names and builds, signer identity, migrate and restart order; what `update.sh` remembers (Task 1) |
| `v2/deploy/ops/test/unit/fixtures.ts` | synthetic manifests, digests and monitor snapshots (Task 1) |
| `v2/deploy/ops/src/domain/compose.ts`, `env-file.ts` | the images override, the resolved compose configuration check, env templates against machine env files (Task 2) |
| `v2/deploy/ops/src/domain/secrets.ts` | every secret file of the machine: path, reader uid, shape; the secret package paths (Task 3) |
| `v2/deploy/ops/src/domain/backup-rules.ts`, `host-job.ts`, `disk-budget.ts` | restic tags and retention, staging names, the 95 % refusal; host-job status transitions and error codes; the disk budget table (Task 4) |
| `v2/deploy/ops/src/domain/update-rules.ts` | migrations applied by one update, `--steps N`, green from the monitor's snapshot (Task 5) |
| `v2/deploy/ops/src/domain/audit.ts`, `v2/docs/security/internet-facing-path.md` | the machine half of the security review (A1–A13) and the checklist (Task 6) |
| `v2/deploy/ops/src/application/ports.ts`, `fetch-release.use-case.ts`, `test/unit/fake-machine.ts` | the ports; verify + pull a release; the in-memory machine (Task 7) |
| `v2/deploy/ops/src/application/update.use-case.ts` | `update.sh`'s orchestration and rollback (Task 8) |
| `v2/deploy/ops/src/application/release.use-case.ts` | the CI release job: build, push, manifest, bundle, sign (Task 9) |
| `v2/deploy/ops/src/application/backup.use-case.ts` | physical, logical + secret package, off-site, erasure-log ship (Task 10) |
| `v2/deploy/ops/src/application/drill.use-case.ts`, `restore.use-case.ts` | the monthly restore drill; a real restore in the spec's order (Task 11) |
| `v2/deploy/ops/src/application/secrets.use-case.ts`, `host-checks.use-case.ts` | `secrets init|check|put`, `env init|check`, `audit`, `disk-budget` (Task 12) |
| `v2/deploy/ops/src/adapters/process.ts`, `host-files.ts` (+ `.spec.ts`), `test/unit/scripted-runner.ts` | the only `child_process` user; the file system, releases, state and host-job files; a scripted runner for unit tests (Task 13, part 2) |
| `v2/deploy/ops/src/adapters/docker.ts` (+ `.spec.ts`), `test/ops/docker.ops.spec.ts` | images, compose, the cluster's superuser, NATS keys and config (Task 14) |
| `v2/deploy/ops/src/adapters/images.ts`, `restic.ts`, `signing.ts`, `buildx.ts` (+ `buildx.spec.ts`), `test/ops/support/{recording-runner,registry}.ts`, `test/ops/{restic,signing}.ops.spec.ts` | third-party image pins; restic; cosign verify/sign; buildx and git; a loopback registry and a throw-away key pair (Task 15) |
| `v2/deploy/ops/src/adapters/host-tools.ts` (+ `.spec.ts`), `postgres-volumes.ts`, `test/ops/support/standin.ts`, `test/ops/{tar-age,pg-volumes}.ops.spec.ts` | phone host, tar + age, monitor snapshot, host probe; drill sandbox, live data volume; the restore-hold stand-in (Task 16) |
| `v2/deploy/ops/src/composition/{config.ts,cli.ts}`, `test/unit/{cli,layering}.spec.ts` | host layout and config files; `jeeta-ops` composition root; the hexagonal rule of the tool (Task 17) |
| `v2/deploy/bundle/Dockerfile`, `v2/services/phone/Dockerfile`, `v2/.gitignore`, `test/ops/images.ops.spec.ts` | the deploy bundle and phone images (Task 18) |
| `v2/deploy/host/{install-host.sh,uninstall-host.sh,host-files.txt,update.sh,ops.env.example,backup.env.example}`, `deploy/host/bin/{jeeta-ops,jeeta}`, `deploy/host/journald/50-jeeta.conf`, `deploy/host/docker/daemon.json`, `deploy/systemd/jeeta-{backup-physical,backup-logical,backup-offsite,restore-drill,erasure-log-ship}.{service,timer}`, `deploy/systemd/jeeta-erasure-log-ship.path`, `test/unit/host-install.spec.ts`, `test/ops/install-host.ops.spec.ts` | the host install (reversible), `update.sh`, the host jobs' units and timers (Task 19) |
| `.github/workflows/v2-ci.yml`, `v2/deploy/ops/test/unit/ci-workflow.spec.ts` | jobs `ops` and `release`, the `jeeta2-*` tag trigger; the test that keeps `release.needs` equal to every other job (Task 20) |
| `v2/deploy/ops/test/ops/ops-chain.ops.spec.ts` | release → verify → bootstrap → backup → off-site → drill against real containers (Task 21) |
| `v2/docs/runbooks/{machine-setup,release-and-update,backup-and-restore,daily-check,incident-response,dead-letters}.md`, `test/unit/runbooks.spec.ts` | the day-to-day runbooks and their consistency test (Task 22) |
| none | the verification of the whole plan and the owner's checks on GitHub and on the machine (Task 23) |

---

### Task 1: The `@jeeta/ops` package, release tags and the release manifest

Spec §13.3 (the tag trap), §12.5, T14; contracts §9.6 with R1–R3, R10. The host tool is one private workspace package, laid out like a service (domain → application → adapters → composition). This task creates the package and its first pure rules: what a v2 release tag is (and that it can never fire v1's `v*.*.*` deploy), what `release.json` holds, which Dockerfile target builds each image, the exact signer identity, and what `update.sh` remembers between runs.

**Files:**
- Create: `v2/deploy/ops/package.json`, `v2/deploy/ops/tsconfig.json`, `v2/deploy/ops/tsconfig.build.json`, `v2/deploy/ops/jest.config.cjs`, `v2/deploy/ops/jest.ops.config.cjs`
- Create: `v2/deploy/ops/src/domain/release.ts`, `v2/deploy/ops/src/domain/ops-state.ts`, `v2/deploy/ops/test/unit/fixtures.ts`
- Modify: `v2/pnpm-workspace.yaml`, `v2/tsconfig.json`, `v2/tsconfig.build.json`, `v2/tools/check-catalog.cjs`, `v2/eslint.config.mjs`
- Test: `v2/deploy/ops/src/domain/release.spec.ts`, `v2/deploy/ops/src/domain/ops-state.spec.ts`

**Interfaces:**
- Consumes: plan 01a — `@jeeta/kernel` (`ok`, `err`, `Result`), `@jeeta/contracts` (`DB_SERVICE_NAMES`, `DbServiceName`, `ServiceName`, `MonitorSnapshotSchema`, `MonitorSnapshot`); plan 01b — the workspace globs `tests/*`, `deploy/nats`; plan 07 — `deploy/jeeta`.
- Produces (`v2/deploy/ops/src/domain/release.ts`): `RELEASE_TAG_RE`, `DIGEST_RE`, `GHCR_REGISTRY_RE`, `REGISTRY_RE`, `REPOSITORY_RE`, `RELEASE_IMAGES` (13 names), `type ReleaseImageName`, `BUNDLE_IMAGE = 'deploy'`, `type AnyImageName`, `IMAGE_BUILDS: Record<AnyImageName, { dockerfile; target }>`, `ReleaseManifestSchema`, `type ReleaseManifest`, `imageRepository(registry, name)`, `digestRef(registry, name, digest)`, `tagRef(registry, name, tag)`, `CERTIFICATE_OIDC_ISSUER`, `certificateIdentity(repository, tag)`, `matchesV1DeployTrigger(tag)`, `type TagProblem = 'NOT_A_RELEASE_TAG' | 'FIRES_V1_DEPLOY'`, `checkReleaseTag(tag): TagProblem | null`, `MIGRATE_STEP`, `MIGRATION_ORDER`, `APP_RESTART_ORDER`, `type AppService`, `COMPOSE_RELEASE_SERVICES`, `COMPOSE_PINNED_SERVICES`.
- Produces (`ops-state.ts`): `InstalledReleaseSchema`, `type InstalledRelease`, `PendingUpdateSchema`, `type PendingUpdate` (`{ tag; firstInstall; natsBefore: string | null; natsChanged; before: Partial<Record<DbServiceName, string[]>>; restarting; phoneBefore: string | null; phoneActivated }`), `OpsStateSchema` (with the optional `pending`), `type OpsState`, `EMPTY_STATE`, `promote(state, installed)` (drops `pending`), `clearPending(state)`, `keptTags(state)`.
- Produces (`test/unit/fixtures.ts`): `d(char)`, `sampleManifest(over?, digestChar?)`, `BOOT_A`, `BOOT_B`, `snapshot(opts?)`.

- [ ] **Step 0: Branch**

From the repository root (plans 01a–09 are merged into `main`):

```bash
git switch main && git pull --ff-only && git switch -c feat/v2-10-operations-baseline
```

Expected: `Switched to a new branch 'feat/v2-10-operations-baseline'`.

- [ ] **Step 1: Create the package shell and register it**

`v2/deploy/ops/package.json`:

```json
{
  "name": "@jeeta/ops",
  "version": "0.0.0",
  "private": true,
  "description": "jeeta-ops: release, update, secrets, backups, restore drill and the machine audit of Jeeta v2 (spec §12).",
  "main": "./dist/composition/cli.js",
  "bin": {
    "jeeta-ops": "./dist/composition/cli.js"
  },
  "files": ["dist"],
  "scripts": {
    "test": "jest --config jest.config.cjs",
    "test:ops": "jest --config jest.ops.config.cjs --runInBand"
  },
  "dependencies": {
    "@jeeta/contracts": "workspace:*",
    "@jeeta/kernel": "workspace:*",
    "zod": "catalog:"
  },
  "devDependencies": {
    "@jeeta/test-kit": "workspace:*"
  }
}
```

`v2/deploy/ops/tsconfig.json` (type-checks sources and tests; contracts §11 b.3 e22):

```json
{
  "extends": "../../tsconfig.base.json",
  "compilerOptions": {
    "noEmit": true,
    "tsBuildInfoFile": "../../.tsbuild/ops.tsbuildinfo",
    "types": ["node", "jest"]
  },
  "include": ["src/**/*.ts", "test/**/*.ts"],
  "references": [
    { "path": "../../libs/kernel/tsconfig.build.json" },
    { "path": "../../libs/contracts/tsconfig.build.json" },
    { "path": "../../libs/test-kit/tsconfig.build.json" }
  ]
}
```

`v2/deploy/ops/tsconfig.build.json`:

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
  "exclude": ["src/**/*.spec.ts"],
  "references": [
    { "path": "../../libs/kernel/tsconfig.build.json" },
    { "path": "../../libs/contracts/tsconfig.build.json" }
  ]
}
```

`v2/deploy/ops/jest.config.cjs`:

```js
/** Unit lane of @jeeta/ops (`pnpm test`): domain, application with the in-memory machine, adapters with a scripted
 *  process runner and temporary directories. No Docker. */
/** @type {import('jest').Config} */
module.exports = {
  ...require('../../jest.base.cjs'),
  displayName: 'ops:unit',
  rootDir: __dirname,
  testMatch: ['<rootDir>/src/**/*.spec.ts', '<rootDir>/test/unit/**/*.spec.ts'],
};
```

`v2/deploy/ops/jest.ops.config.cjs`:

```js
/** CI lane `ops` (`pnpm --filter @jeeta/ops test:ops`): the adapters and the release → verify → backup → drill chain
 *  against real Docker containers (restic, cosign, a loopback registry, PostgreSQL), the bundle and phone images and
 *  the host install cycle. Needs Docker, buildx and `age` on PATH; fails, never skips, without them (spec §13.1). */
/** @type {import('jest').Config} */
module.exports = {
  ...require('../../jest.base.cjs'),
  displayName: 'ops:docker',
  rootDir: __dirname,
  testMatch: ['<rootDir>/test/ops/**/*.ops.spec.ts'],
  testTimeout: 1_800_000,
};
```

Register the package:

- In `v2/pnpm-workspace.yaml`, under `packages:`, add the line `  - deploy/ops` directly after the line `  - deploy/nats`.
- In `v2/tsconfig.json`, add `{ "path": "deploy/ops" }` to `references`; in `v2/tsconfig.build.json`, add `{ "path": "deploy/ops/tsconfig.build.json" }` to `references`.
- In `v2/tools/check-catalog.cjs`, on the `const dirs = [...]` line, replace `'deploy/nats',` with `'deploy/nats', 'deploy/ops',` and touch nothing else on that line. Plan 07 (merged before this branch) already inserted `'deploy/jeeta'` right after `'deploy/nats'`, and plans 04 and 05 added `'console'` and `'experiments'`; keep every one of those entries. `deploy` is never added as a whole directory (each package under `deploy/` is named on its own, as in `pnpm-workspace.yaml`). The result is contracts §11 b.12:

```js
const dirs = ['.', 'console', 'deploy/nats', 'deploy/ops', 'deploy/jeeta', ...['libs', 'services', 'tools', 'tests', 'experiments'].flatMap((d) =>
```
- In `v2/eslint.config.mjs`, append this object as the last argument of `defineConfig(…)` (after every existing block):

```js
  {
    // Plan 10: the host tool's core (deploy/ops) follows the hexagonal rule of spec §6.1 — no clock, no environment,
    // no timers, no Node built-ins; the file system and child processes are reached through ports.
    files: ['deploy/ops/src/domain/**/*.ts', 'deploy/ops/src/application/**/*.ts'],
    ignores: ['**/*.spec.ts'],
    rules: {
      'no-restricted-globals': [
        'error',
        { name: 'process', message: 'read configuration in composition/ only' },
        { name: 'setTimeout', message: 'use the Sleeper port' },
        { name: 'setInterval', message: 'use the Sleeper port' },
        { name: 'setImmediate', message: 'use the Sleeper port' },
        { name: 'Buffer', message: 'reach bytes through a port' },
      ],
      'no-restricted-syntax': [
        'error',
        { selector: "NewExpression[callee.name='Date'][arguments.length=0]", message: 'use the Clock port' },
        { selector: "CallExpression[callee.object.name='Date'][callee.property.name='now']", message: 'use the Clock port' },
      ],
      'no-restricted-imports': ['error', { patterns: [{ group: ['node:*', 'fs', 'fs/*', 'child_process', 'path', 'os'], message: 'IO belongs to src/adapters (spec §6.1)' }] }],
    },
  },
```

Run: `pnpm install && pnpm check:catalog`
Expected: the install adds the workspace package `@jeeta/ops` (lock file updated; no new third-party package), then `catalog check OK (<n> package.json files)` with `<n>` one more than before.

- [ ] **Step 2: Write the failing tests**

`v2/deploy/ops/test/unit/fixtures.ts`:

```ts
// Synthetic data for the unit tests of @jeeta/ops: no real host, address, digest or secret (spec §10.6).
import { MonitorSnapshotSchema, type MonitorSnapshot, type ServiceName } from '@jeeta/contracts';
import { RELEASE_IMAGES, type ReleaseManifest } from '../../src/domain/release';

/** A digest made of one repeated hex character (`d('a')` = sha256:aaaa…). */
export const d = (c: string): string => `sha256:${c.repeat(64)}`;

export function sampleManifest(over: Partial<ReleaseManifest> = {}, digestChar = 'a'): ReleaseManifest {
  const images = Object.fromEntries(RELEASE_IMAGES.map((n) => [n, d(digestChar)])) as ReleaseManifest['images'];
  return {
    v: 1, tag: 'jeeta2-0.2.0', commit: '0123456789abcdef0123456789abcdef01234567', createdAt: '2026-10-03T08:00:00.000Z',
    registry: 'ghcr.io/acme', images, ...over,
  };
}

export const BOOT_A = '01900000-0000-7000-8000-00000000a001';
export const BOOT_B = '01900000-0000-7000-8000-00000000b001';
const ALL: ServiceName[] = ['auth', 'mail', 'conversation', 'agent', 'phone', 'monitor', 'gateway'];

/** A valid MonitorSnapshot whose service rows carry the given instance suffix and green flags. */
export function snapshot(opts: { boot?: string; instanceSuffix?: string; notGreen?: ServiceName[]; missing?: ServiceName[] } = {}): MonitorSnapshot {
  const at = '2026-10-03T08:00:00.000Z';
  const services = ALL.filter((s) => !(opts.missing ?? []).includes(s)).map((service) => ({
    service, instance: `${service}-host:${opts.instanceSuffix ?? '1'}`, version: '0.2.0', startedAt: at, lastBeatAgeMs: 400,
    heartbeat: 'up' as const, stale: false, restarts5m: 0, restarts10m: 0, green: !(opts.notGreen ?? []).includes(service),
  }));
  return MonitorSnapshotSchema.parse({
    bootId: opts.boot ?? BOOT_A, seq: 1, at, startedAt: at, warmingUp: false, overall: 'green',
    bus: { connected: true }, db: { up: true },
    control: { sendsHalted: false, aiMode: 'ON', metaRiskAccepted: null, readAgeMs: 100 },
    services, checks: [], ports: [], incidents: [], probes: [], hops: [], maintenance: [],
    dlq: { unredriven: 0, unredrivenP1: 0, recent: [] }, probeEmailBudget: { usedLast24h: 0, limit: 100 },
  });
}
```

`v2/deploy/ops/src/domain/release.spec.ts`:

```ts
import {
  certificateIdentity, checkReleaseTag, digestRef, IMAGE_BUILDS, matchesV1DeployTrigger, RELEASE_IMAGES, ReleaseManifestSchema,
} from './release';
import { sampleManifest } from '../../test/unit/fixtures';

describe('release tags (spec §13.3: v2 tags never start with "v")', () => {
  it.each(['jeeta2-0.1.0', 'jeeta2-1.12.3', 'jeeta2-0.3.0-rc.1'])('%s is a release tag that leaves v1 alone', (t) => {
    expect(checkReleaseTag(t)).toBeNull();
    expect(matchesV1DeployTrigger(t)).toBe(false);
  });
  it.each(['v2-0.1.0', 'v2.0.0', 'v0.1.0-jeeta2'])('%s would fire v1’s production deploy (v*.*.*)', (t) => {
    expect(matchesV1DeployTrigger(t)).toBe(true);
    expect(checkReleaseTag(t)).toBe('FIRES_V1_DEPLOY');
  });
  it.each(['jeeta2-1.0', 'jeeta2-01.0.0', 'jeeta-1.0.0', 'jeeta2-1.0.0/x', ''])('%s is refused', (t) => {
    expect(checkReleaseTag(t)).toBe('NOT_A_RELEASE_TAG');
  });
});

describe('release manifest (R2)', () => {
  it('accepts a manifest naming every image once', () => {
    expect(ReleaseManifestSchema.safeParse(sampleManifest()).success).toBe(true);
  });
  it('refuses a missing image, an unknown image, a tag reference instead of a digest, an upper-case registry', () => {
    const m = sampleManifest();
    const withoutPhone: Record<string, string> = { ...m.images };
    delete withoutPhone['phone'];
    expect(ReleaseManifestSchema.safeParse({ ...m, images: withoutPhone }).success).toBe(false);
    expect(ReleaseManifestSchema.safeParse({ ...m, images: { ...m.images, extra: m.images.auth } }).success).toBe(false);
    expect(ReleaseManifestSchema.safeParse({ ...m, images: { ...m.images, auth: 'latest' } }).success).toBe(false);
    expect(ReleaseManifestSchema.safeParse({ ...m, registry: 'ghcr.io/Owner' }).success).toBe(false);
    expect(ReleaseManifestSchema.safeParse({ ...m, tag: 'v2-0.1.0' }).success).toBe(false);
  });
  it('builds every image from a Dockerfile target and names references by digest', () => {
    for (const name of [...RELEASE_IMAGES, 'deploy'] as const) expect(IMAGE_BUILDS[name].dockerfile).toMatch(/Dockerfile$/);
    expect(digestRef('ghcr.io/acme', 'auth', `sha256:${'a'.repeat(64)}`)).toBe(`ghcr.io/acme/jeeta-v2-auth@sha256:${'a'.repeat(64)}`);
  });
  it('pins the signer to the v2 workflow of exactly the tag being installed (R3)', () => {
    expect(certificateIdentity('acme/kds', 'jeeta2-0.2.0')).toBe('https://github.com/acme/kds/.github/workflows/v2-ci.yml@refs/tags/jeeta2-0.2.0');
  });
});
```

`v2/deploy/ops/src/domain/ops-state.spec.ts`:

```ts
import { clearPending, EMPTY_STATE, keptTags, OpsStateSchema, promote, type InstalledRelease, type PendingUpdate } from './ops-state';
import { d } from '../../test/unit/fixtures';

const rel = (tag: string, phone: string | null = null): InstalledRelease => ({ tag, bundleDigest: d('a'), installedAt: '2026-10-03T08:00:00.000Z', phoneRelease: phone });

describe('what update.sh remembers (R5: /var/lib/jeeta/ops/state.json)', () => {
  it('promotes the new release and keeps the old one as the rollback target', () => {
    const one = promote(EMPTY_STATE, rel('jeeta2-0.1.0'));
    expect(one).toEqual({ v: 1, current: rel('jeeta2-0.1.0'), previous: null, lastPruneAt: null });
    const two = promote(one, rel('jeeta2-0.2.0', 'jeeta2-0.2.0'));
    expect(two.current?.tag).toBe('jeeta2-0.2.0');
    expect(two.previous?.tag).toBe('jeeta2-0.1.0');
    expect(keptTags(two)).toEqual(['jeeta2-0.2.0', 'jeeta2-0.1.0']);
    expect(keptTags(EMPTY_STATE)).toEqual([]);
  });
  it('refuses a state file naming a v-tag or a malformed digest', () => {
    expect(OpsStateSchema.safeParse({ ...EMPTY_STATE, current: rel('v2-0.1.0') }).success).toBe(false);
    expect(OpsStateSchema.safeParse({ ...EMPTY_STATE, current: { ...rel('jeeta2-0.1.0'), bundleDigest: 'sha256:abc' } }).success).toBe(false);
    expect(OpsStateSchema.safeParse(promote(EMPTY_STATE, rel('jeeta2-0.1.0'))).success).toBe(true);
  });
  it('records an update in progress and drops it on promote (an interrupted update is rolled back by the next run)', () => {
    const pending: PendingUpdate = {
      tag: 'jeeta2-0.2.0', firstInstall: false, natsBefore: null, natsChanged: false, before: { auth: ['20261002000000_baseline'] },
      restarting: true, phoneBefore: null, phoneActivated: false,
    };
    const s = { ...promote(EMPTY_STATE, rel('jeeta2-0.1.0')), pending };
    expect(OpsStateSchema.safeParse(s).success).toBe(true);
    expect(OpsStateSchema.safeParse({ ...s, pending: { ...pending, before: { gateway: [] } } }).success).toBe(false);
    expect(promote(s, rel('jeeta2-0.2.0'))).not.toHaveProperty('pending');
    expect(clearPending(s)).toEqual(promote(EMPTY_STATE, rel('jeeta2-0.1.0')));
  });
});
```

- [ ] **Step 3: Run them and see them fail**

Run: `pnpm --filter @jeeta/ops test`
Expected: FAIL — `Cannot find module '../../src/domain/release' from 'test/unit/fixtures.ts'` (and `Cannot find module './ops-state'`), 2 suites failed.

- [ ] **Step 4: Implement**

`v2/deploy/ops/src/domain/release.ts`:

```ts
// v2/deploy/ops/src/domain/release.ts — what one v2 release is (spec §12.5, §13.3, T14; contracts §9.6 with R1–R3).
// Pure: no IO, no clock.
import { z } from 'zod';
import type { DbServiceName } from '@jeeta/contracts';

/** Spec §13.3: v2 release tags never start with "v" (v1's production deploy fires on `v*.*.*`). */
export const RELEASE_TAG_RE = /^jeeta2-(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)(?:-[0-9A-Za-z.-]{1,40})?$/;
export const DIGEST_RE = /^sha256:[0-9a-f]{64}$/;
/** ghcr.io/<owner>, lower case (GHCR refuses upper-case repository names): the only registry a machine accepts. */
export const GHCR_REGISTRY_RE = /^ghcr\.io\/[a-z0-9](?:[a-z0-9-]{0,37}[a-z0-9])?$/;
/** A manifest may also name a loopback registry (the release chain's contract test); update.sh compares the manifest's
 *  registry with the machine's JEETA_REGISTRY, which only GHCR_REGISTRY_RE admits. */
export const REGISTRY_RE = /^(?:ghcr\.io|127\.0\.0\.1:\d{2,5})\/[a-z0-9](?:[a-z0-9-]{0,37}[a-z0-9])?$/;
/** <owner>/<repo> of the public repository whose workflow signs the images. */
export const REPOSITORY_RE = /^[A-Za-z0-9](?:[A-Za-z0-9-]{0,38})\/[A-Za-z0-9._-]{1,100}$/;

/** Every image one release ships besides the deploy bundle (contracts §9.6, R11; the gateway has no database and so
 *  no migrate image; the phone image is unpacked on the host, spec §12.1). */
export const RELEASE_IMAGES = [
  'auth', 'auth-migrate', 'mail', 'mail-migrate', 'conversation', 'conversation-migrate', 'agent', 'agent-migrate',
  'monitor', 'monitor-migrate', 'gateway', 'phone', 'nats-provision',
] as const;
export type ReleaseImageName = (typeof RELEASE_IMAGES)[number];
/** The signed deploy bundle (R1): compose file, env templates, host units, runbooks, host tools and release.json. */
export const BUNDLE_IMAGE = 'deploy' as const;
export type AnyImageName = ReleaseImageName | typeof BUNDLE_IMAGE;

/** What the release job builds for each image: Dockerfile (relative to v2/) and build target. */
export const IMAGE_BUILDS: Readonly<Record<AnyImageName, { dockerfile: string; target: string }>> = {
  auth: { dockerfile: 'services/auth/Dockerfile', target: 'runtime' },
  'auth-migrate': { dockerfile: 'services/auth/Dockerfile', target: 'migrate' },
  mail: { dockerfile: 'services/mail/Dockerfile', target: 'runtime' },
  'mail-migrate': { dockerfile: 'services/mail/Dockerfile', target: 'migrate' },
  conversation: { dockerfile: 'services/conversation/Dockerfile', target: 'runtime' },
  'conversation-migrate': { dockerfile: 'services/conversation/Dockerfile', target: 'migrate' },
  agent: { dockerfile: 'services/agent/Dockerfile', target: 'runtime' },
  'agent-migrate': { dockerfile: 'services/agent/Dockerfile', target: 'migrate' },
  monitor: { dockerfile: 'services/monitor/Dockerfile', target: 'runtime' },
  'monitor-migrate': { dockerfile: 'services/monitor/Dockerfile', target: 'migrate' },
  gateway: { dockerfile: 'services/gateway/Dockerfile', target: 'runtime' },
  phone: { dockerfile: 'services/phone/Dockerfile', target: 'release' },
  'nats-provision': { dockerfile: 'deploy/nats/Dockerfile', target: 'runtime' },
  deploy: { dockerfile: 'deploy/bundle/Dockerfile', target: 'bundle' },
};

/** `release.json` at the root of the deploy bundle (R2). Written by the release job after every image was pushed. */
export const ReleaseManifestSchema = z.object({
  v: z.literal(1),
  tag: z.string().regex(RELEASE_TAG_RE),
  commit: z.string().regex(/^[0-9a-f]{40}$/),
  createdAt: z.iso.datetime(),
  registry: z.string().regex(REGISTRY_RE),
  /** Exhaustive: zod 4 refuses a record over an enum that misses a key or carries an unknown one. */
  images: z.record(z.enum(RELEASE_IMAGES), z.string().regex(DIGEST_RE)),
});
export type ReleaseManifest = z.infer<typeof ReleaseManifestSchema>;

export const imageRepository = (registry: string, name: AnyImageName): string => `${registry}/jeeta-v2-${name}`;
export const digestRef = (registry: string, name: AnyImageName, digest: string): string =>
  `${imageRepository(registry, name)}@${digest}`;
export const tagRef = (registry: string, name: AnyImageName, tag: string): string => `${imageRepository(registry, name)}:${tag}`;

export const CERTIFICATE_OIDC_ISSUER = 'https://token.actions.githubusercontent.com' as const;
/** R3: the exact signer identity of one release — the v2 workflow running for exactly this tag (contracts §9.6 allows
 *  any jeeta2-* tag; update.sh pins the one it installs, so an older signed image cannot be passed off as this one). */
export const certificateIdentity = (repository: string, tag: string): string =>
  `https://github.com/${repository}/.github/workflows/v2-ci.yml@refs/tags/${tag}`;

/** GitHub's tag filter `v*.*.*` of v1's deploy.yml (`*` = any characters except `/`). A v2 tag must never match it. */
export const matchesV1DeployTrigger = (tag: string): boolean => /^v[^/]*\.[^/]*\.[^/]*$/.test(tag);

export type TagProblem = 'NOT_A_RELEASE_TAG' | 'FIRES_V1_DEPLOY';
export function checkReleaseTag(tag: string): TagProblem | null {
  if (matchesV1DeployTrigger(tag)) return 'FIRES_V1_DEPLOY';
  return RELEASE_TAG_RE.test(tag) ? null : 'NOT_A_RELEASE_TAG';
}

/** The migrate step of each database service: a compose one-shot, or the phone CLI on the host (contracts §6.5(i)). */
export const MIGRATE_STEP: Readonly<Record<DbServiceName, { kind: 'compose'; service: string } | { kind: 'phone-host' }>> = {
  auth: { kind: 'compose', service: 'auth-migrate' },
  mail: { kind: 'compose', service: 'mail-migrate' },
  conversation: { kind: 'compose', service: 'conversation-migrate' },
  agent: { kind: 'compose', service: 'agent-migrate' },
  monitor: { kind: 'compose', service: 'monitor-migrate' },
  phone: { kind: 'phone-host' },
};
/** Order of migrations and of restarts (the judge first: the monitor decides "green", spec §12.5). */
export const MIGRATION_ORDER: readonly DbServiceName[] = ['monitor', 'auth', 'mail', 'conversation', 'agent', 'phone'];
export const APP_RESTART_ORDER = ['monitor', 'auth', 'mail', 'conversation', 'agent', 'gateway'] as const;
export type AppService = (typeof APP_RESTART_ORDER)[number];
/** Compose services whose `image:` comes from the manifest (the override of R4). */
export const COMPOSE_RELEASE_SERVICES: readonly ReleaseImageName[] = [
  'auth', 'auth-migrate', 'mail', 'mail-migrate', 'conversation', 'conversation-migrate', 'agent', 'agent-migrate',
  'monitor', 'monitor-migrate', 'gateway', 'nats-provision',
];
/** Compose services pinned by the compose file itself (third-party images by digest). */
export const COMPOSE_PINNED_SERVICES = ['postgres', 'nats', 'cloudflared'] as const;
```

`v2/deploy/ops/src/domain/ops-state.ts`:

```ts
// v2/deploy/ops/src/domain/ops-state.ts — what update.sh remembers between runs (R5: /var/lib/jeeta/ops/state.json):
// the active release and the one before it, which a failed update returns to (spec §12.5 "önceki imaja döner"), and the
// record of an update that is changing the machine right now. Pure.
import { z } from 'zod';
import { DB_SERVICE_NAMES } from '@jeeta/contracts';
import { DIGEST_RE, RELEASE_TAG_RE } from './release';

const PHONE_RELEASE_RE = /^[A-Za-z0-9._-]{1,64}$/;

export const InstalledReleaseSchema = z.object({
  tag: z.string().regex(RELEASE_TAG_RE),
  bundleDigest: z.string().regex(DIGEST_RE),
  installedAt: z.iso.datetime(),
  /** The phone release directory name under /opt/jeeta-phone/releases, or null when the phone host stack is absent. */
  phoneRelease: z.string().regex(PHONE_RELEASE_RE).nullable(),
});
export type InstalledRelease = z.infer<typeof InstalledReleaseSchema>;

/** An update that has begun to change the machine (spec §12.5): written before its first change and before each phase,
 *  dropped by `promote` or by the rollback. A power loss, a killed process or a crash leaves it behind, and the next
 *  `jeeta-ops update` rolls that update back before it does anything else (UPDATE_INTERRUPTED). */
export const PendingUpdateSchema = z.object({
  tag: z.string().regex(RELEASE_TAG_RE),
  firstInstall: z.boolean(),
  /** nats.conf before the update (public keys only, contracts §5.1); restored when natsChanged. */
  natsBefore: z.string().nullable(),
  natsChanged: z.boolean(),
  /** The applied migrations of each database before the update: what it applied is recomputed from them. */
  before: z.partialRecord(z.enum(DB_SERVICE_NAMES), z.array(z.string())),
  /** The ordered restarts began: any app service may run the new images. */
  restarting: z.boolean(),
  /** The phone release that ran before the update (null: no phone host stack, or none active). */
  phoneBefore: z.string().regex(PHONE_RELEASE_RE).nullable(),
  phoneActivated: z.boolean(),
});
export type PendingUpdate = z.infer<typeof PendingUpdateSchema>;

export const OpsStateSchema = z.object({
  v: z.literal(1),
  current: InstalledReleaseSchema.nullable(),
  previous: InstalledReleaseSchema.nullable(),
  /** Off-site prune bookkeeping (backup-rules `shouldPrune`). */
  lastPruneAt: z.iso.datetime().nullable(),
  /** Present only while an update is changing the machine (or after one stopped half-way). */
  pending: PendingUpdateSchema.optional(),
});
export type OpsState = z.infer<typeof OpsStateSchema>;

export const EMPTY_STATE: OpsState = { v: 1, current: null, previous: null, lastPruneAt: null };

/** The same state without an update in progress. */
export const clearPending = (s: OpsState): OpsState => ({ v: 1, current: s.current, previous: s.previous, lastPruneAt: s.lastPruneAt });

/** After a successful update: the new release becomes current, the old current becomes previous, nothing is pending. */
export const promote = (s: OpsState, installed: InstalledRelease): OpsState => ({ v: 1, current: installed, previous: s.current, lastPruneAt: s.lastPruneAt });
/** Release directories and images worth keeping: the current and the previous one (rollback target). */
export const keptTags = (s: OpsState): string[] => [s.current?.tag, s.previous?.tag].filter((t): t is string => t !== undefined);
```

- [ ] **Step 5: Run them and see them pass**

Run: `pnpm --filter @jeeta/ops test && pnpm typecheck && pnpm lint`
Expected: `Tests: 18 passed, 18 total` (2 suites); `typecheck` and `lint` exit 0 without output.

- [ ] **Step 6: Commit**

```bash
cd ..
git add v2/deploy/ops v2/pnpm-workspace.yaml v2/pnpm-lock.yaml v2/tsconfig.json v2/tsconfig.build.json v2/tools/check-catalog.cjs v2/eslint.config.mjs
git commit -m "feat(v2-ops): add the operations tool package with release tags and the release manifest"
cd v2
```

---

### Task 2: The images override, the resolved compose check and env drift

Spec §12.1 (compose row: `restart: unless-stopped`, non-root, read-only root, bounded logs, images by digest; no container reaches the Docker socket, the evidence directory or the host loopback), §5.3 (ports only on `127.0.0.1`), §9.7 (5 × 20 MB), §12.4 (the tunnel connects outward); contracts §9.5 with R4, D61, fitness rule 10 at install time. `update.sh` never trusts a compose file by reading its text: it asks `docker compose config --format json` for the resolved configuration of the release and checks it with `checkComposeConfig` before anything starts. It also compares the machine's env files with the release's templates, so a release that needs a new setting stops before a migration runs.

**Files:**
- Create: `v2/deploy/ops/src/domain/compose.ts`, `v2/deploy/ops/src/domain/env-file.ts`
- Test: `v2/deploy/ops/src/domain/compose.spec.ts`, `v2/deploy/ops/src/domain/env-file.spec.ts`

**Interfaces:**
- Consumes: Task 1 — `COMPOSE_RELEASE_SERVICES`, `COMPOSE_PINNED_SERVICES`, `digestRef`, `type ReleaseManifest`; `d`, `sampleManifest` (fixtures).
- Produces (`compose.ts`): `COMPOSE_PROJECT = 'jeeta-v2'`, `renderImagesOverride(m): string`, `imageEnvironment(m): Record<string, string>`, `renderComposeEnv(m, etc): string` (the `--env-file` for compose commands run by hand, R4), `interface ComposeServiceView { name; image; user: string | null; readOnly; privileged; networkMode: string | null; pid: string | null; capAdd: string[]; devices: string[]; restart: string | null; publishedHostIps: string[]; volumeSources: string[]; logging: { driver; maxSize; maxFile }; environment: Record<string, string> }`, `checkComposeConfig(services, m | null): string[]`, `looksLikeSecretKey(key): boolean`.
- Produces (`env-file.ts`): `interface EnvTemplate { required: string[]; optional: string[] }`, `parseEnvTemplate(text, label)`, `envFileKeys(text, label)`, `interface EnvDrift { file; missing; unknown; duplicated; secretLooking }`, `compareEnv(file, template, actualKeys)`, `driftBlocks(drift): boolean`.

- [ ] **Step 1: Write the failing tests**

`v2/deploy/ops/src/domain/compose.spec.ts`:

```ts
import { checkComposeConfig, imageEnvironment, looksLikeSecretKey, renderComposeEnv, renderImagesOverride, type ComposeServiceView } from './compose';
import { COMPOSE_PINNED_SERVICES, COMPOSE_RELEASE_SERVICES, digestRef } from './release';
import { d, sampleManifest } from '../../test/unit/fixtures';

const m = sampleManifest();
const good = (name: string): ComposeServiceView => {
  const app = ['gateway', 'auth', 'mail', 'conversation', 'agent', 'monitor'].includes(name);
  const oneShot = name === 'nats-provision' || name.endsWith('-migrate');
  const release = (COMPOSE_RELEASE_SERVICES as readonly string[]).includes(name);
  return {
    name,
    image: release ? digestRef(m.registry, name as (typeof COMPOSE_RELEASE_SERVICES)[number], m.images[name as (typeof COMPOSE_RELEASE_SERVICES)[number]]) : `library/${name}:1@${d('b')}`,
    user: app ? '10120:10120' : null, readOnly: app, privileged: false, networkMode: 'jeeta-v2', pid: null, capAdd: [], devices: [],
    restart: oneShot ? 'no' : 'unless-stopped', publishedHostIps: app ? ['127.0.0.1'] : [], volumeSources: [],
    logging: { driver: 'json-file', maxSize: '20m', maxFile: '5' }, environment: { NATS_NKEY_SEED_FILE: '/run/secrets/nats_seed' },
  };
};
const stack = (): ComposeServiceView[] => [...COMPOSE_RELEASE_SERVICES, ...COMPOSE_PINNED_SERVICES].map(good);
const replace = (name: string, over: Partial<ComposeServiceView>): ComposeServiceView[] =>
  stack().map((s) => (s.name === name ? { ...s, ...over } : s));

describe('images override (R4)', () => {
  it('replaces every release service image with the manifest digest, nothing else', () => {
    const text = renderImagesOverride(m);
    for (const s of COMPOSE_RELEASE_SERVICES) expect(text).toContain(`  ${s}:\n    image: ghcr.io/acme/jeeta-v2-${s}@${d('a')}\n`);
    expect(text).not.toMatch(/postgres|cloudflared|<owner>|<digest>/);
    expect(imageEnvironment(m)['JEETA_IMAGE_NATS_PROVISION']).toBe(`ghcr.io/acme/jeeta-v2-nats-provision@${d('a')}`);
  });
  it('writes the same values as an env file for compose commands run by hand', () => {
    const env = renderComposeEnv(m, '/etc/jeeta').split('\n');
    expect(env[1]).toBe('JEETA_ETC=/etc/jeeta');
    expect(env).toContain(`JEETA_IMAGE_MAIL_MIGRATE=ghcr.io/acme/jeeta-v2-mail-migrate@${d('a')}`);
    expect(env.filter((l) => l.startsWith('JEETA_IMAGE_'))).toHaveLength(12);
  });
});

describe('resolved compose configuration (spec §5.3, §9.7, §10.5, §12.1)', () => {
  it('passes the template stack', () => {
    expect(checkComposeConfig(stack(), m)).toEqual([]);
  });
  it.each<[string, string, Partial<ComposeServiceView>, RegExp]>([
    ['a port on every address', 'gateway', { publishedHostIps: [''] }, /gateway: publishes a port on "0.0.0.0"/],
    ['a placeholder image', 'auth', { image: 'ghcr.io/<owner>/jeeta-v2-auth@sha256:<digest>' }, /auth: image .* not pinned by digest/],
    ['an image of another release', 'mail', { image: `ghcr.io/acme/jeeta-v2-mail@${d('c')}` }, /mail: image .* is not the release's/],
    ['the Docker socket', 'monitor', { volumeSources: ['/var/run/docker.sock'] }, /monitor: mounts \/var\/run\/docker.sock/],
    ['the evidence directory', 'agent', { volumeSources: ['/var/lib/jeeta-phone/evidence'] }, /agent: mounts \/var\/lib\/jeeta-phone/],
    ['host networking', 'conversation', { networkMode: 'host' }, /conversation: shares the host's network/],
    ['privileged', 'nats', { privileged: true }, /nats: privileged/],
    ['a writable root', 'gateway', { readOnly: false }, /gateway: root file system is writable/],
    ['root', 'auth', { user: '0:0' }, /auth: runs as root/],
    ['unbounded logs', 'postgres', { logging: { driver: 'local', maxSize: null, maxFile: null } }, /postgres: log limit/],
    ['a restarting one-shot', 'auth-migrate', { restart: 'always' }, /auth-migrate: one-shot step restarts/],
    ['a published tunnel', 'cloudflared', { publishedHostIps: ['127.0.0.1'] }, /cloudflared: publishes a port/],
    ['a secret in environment', 'agent', { environment: { ANTHROPIC_API_KEY: 'x'.repeat(40) } }, /agent: environment ANTHROPIC_API_KEY holds a secret/],
  ])('refuses %s', (_label, name, over, re) => {
    expect(checkComposeConfig(replace(name, over), m).join('\n')).toMatch(re);
  });
  it('refuses a stack without the tunnel or a migrate step', () => {
    const problems = checkComposeConfig(stack().filter((s) => s.name !== 'cloudflared' && s.name !== 'mail-migrate'), m);
    expect(problems).toEqual(expect.arrayContaining(['cloudflared: missing from the compose configuration', 'mail-migrate: missing from the compose configuration']));
  });
  it('names secret-looking keys but not the *_FILE paths or look-alikes', () => {
    expect(['DB_PASSWORD', 'TUNNEL_TOKEN', 'ANTHROPIC_API_KEY', 'S3_SECRET', 'AWS_CREDENTIALS'].filter(looksLikeSecretKey)).toHaveLength(5);
    expect(['ANTHROPIC_API_KEY_FILE', 'AUTH_SECRET_KEYS_FILE', 'AUTH_SEED_OPERATOR_EMAIL', 'MAIL_ALLOW_PRIVATE_HOSTS', 'GATEWAY_CF_ACCESS_AUD', 'AUTH_REFRESH_TOLERANCE_SEC'].filter(looksLikeSecretKey)).toEqual([]);
  });
});
```

`v2/deploy/ops/src/domain/env-file.spec.ts`:

```ts
import { compareEnv, driftBlocks, envFileKeys, parseEnvTemplate } from './env-file';

const TEMPLATE = ['# monitor (contracts §6.6(a))', 'NATS_URL=nats://nats:4222', 'MONITOR_CONSOLE_URL=https://console.example.com', '#MONITOR_TIMESYNC_FLAG_FILE=', ''].join('\n');

describe('env templates against the machine files (spec §13.2 rule 10 at install time)', () => {
  it('reads required and optional (#KEY=) keys', () => {
    expect(parseEnvTemplate(TEMPLATE, 't')).toEqual({ required: ['NATS_URL', 'MONITOR_CONSOLE_URL'], optional: ['MONITOR_TIMESYNC_FLAG_FILE'] });
  });
  it('refuses a malformed line with its number and without echoing it', () => {
    expect(() => parseEnvTemplate('NATS_URL=x\nsecret value here', 'monitor.env')).toThrow('monitor.env:2: not a KEY=value line');
  });
  it('blocks on a missing required key, passes when only an optional key is unset', () => {
    const t = parseEnvTemplate(TEMPLATE, 't');
    const missing = compareEnv('monitor.env', t, envFileKeys('NATS_URL=nats://nats:4222\n', 'm'));
    expect(missing.missing).toEqual(['MONITOR_CONSOLE_URL']);
    expect(driftBlocks(missing)).toBe(true);
    const fine = compareEnv('monitor.env', t, ['NATS_URL', 'MONITOR_CONSOLE_URL']);
    expect(driftBlocks(fine)).toBe(false);
  });
  it('reports an unknown key without blocking, blocks on a duplicate or a secret-looking key', () => {
    const t = parseEnvTemplate(TEMPLATE, 't');
    expect(compareEnv('f', t, ['NATS_URL', 'MONITOR_CONSOLE_URL', 'OLD_SETTING']).unknown).toEqual(['OLD_SETTING']);
    expect(driftBlocks(compareEnv('f', t, ['NATS_URL', 'MONITOR_CONSOLE_URL', 'OLD_SETTING']))).toBe(false);
    expect(driftBlocks(compareEnv('f', t, ['NATS_URL', 'NATS_URL', 'MONITOR_CONSOLE_URL']))).toBe(true);
    expect(compareEnv('f', t, ['NATS_URL', 'MONITOR_CONSOLE_URL', 'TELEGRAM_TOKEN']).secretLooking).toEqual(['TELEGRAM_TOKEN']);
  });
});
```

- [ ] **Step 2: Run them and see them fail**

Run: `pnpm --filter @jeeta/ops exec jest --config jest.config.cjs src/domain/compose.spec.ts src/domain/env-file.spec.ts`
Expected: FAIL — `Cannot find module './compose' from 'src/domain/compose.spec.ts'` and `Cannot find module './env-file' from 'src/domain/env-file.spec.ts'`.

- [ ] **Step 3: Implement**

`v2/deploy/ops/src/domain/compose.ts`:

```ts
// v2/deploy/ops/src/domain/compose.ts — how a release's digests reach `docker compose` (R4) and what a resolved compose
// configuration may contain (spec §12.1, §5.3, §9.7, §10.5; contracts §9.5). Pure.
import { COMPOSE_PINNED_SERVICES, COMPOSE_RELEASE_SERVICES, digestRef, type ReleaseManifest } from './release';

export const COMPOSE_PROJECT = 'jeeta-v2' as const;

/** R4: `<release>/images.yaml`, layered after deploy/compose/compose.yaml. Replaces every `ghcr.io/<owner>/…@sha256:<digest>`
 *  placeholder of the committed compose file with the release's real reference. */
export function renderImagesOverride(m: ReleaseManifest): string {
  const lines = ['# Generated by jeeta-ops for ' + m.tag + ' (commit ' + m.commit + '). Do not edit.', 'services:'];
  for (const s of COMPOSE_RELEASE_SERVICES) {
    lines.push(`  ${s}:`, `    image: ${digestRef(m.registry, s, m.images[s])}`);
  }
  return `${lines.join('\n')}\n`;
}

/** R4: `JEETA_IMAGE_<NAME>` for every image, for compose files that reference an image through a variable. */
export function imageEnvironment(m: ReleaseManifest): Record<string, string> {
  const env: Record<string, string> = {};
  for (const s of COMPOSE_RELEASE_SERVICES) {
    env[`JEETA_IMAGE_${s.toUpperCase().replace(/-/g, '_')}`] = digestRef(m.registry, s, m.images[s]);
  }
  return env;
}

/** R4: `<release>/compose.env`, the `--env-file` an operator passes to `docker compose` by hand (runbooks), so the
 *  compose file's `${JEETA_IMAGE_*:?}` and `${JEETA_ETC}` resolve exactly as update.sh resolves them. No secret. */
export function renderComposeEnv(m: ReleaseManifest, etc: string): string {
  const lines = [`# Generated by jeeta-ops for ${m.tag}. Do not edit.`, `JEETA_ETC=${etc}`];
  for (const [k, v] of Object.entries(imageEnvironment(m))) lines.push(`${k}=${v}`);
  return `${lines.join('\n')}\n`;
}

/** One service of `docker compose config --format json`, reduced to what the checks below read. */
export interface ComposeServiceView {
  name: string;
  image: string;
  user: string | null;
  readOnly: boolean;
  privileged: boolean;
  networkMode: string | null;
  pid: string | null;
  capAdd: string[];
  devices: string[];
  restart: string | null;
  /** host_ip of each published port ("" when the port binds every address). */
  publishedHostIps: string[];
  /** Bind-mount and volume sources. */
  volumeSources: string[];
  logging: { driver: string | null; maxSize: string | null; maxFile: string | null };
  /** Values of `environment:` (secrets never belong here, D61). */
  environment: Record<string, string>;
}

const APP = new Set(['gateway', 'auth', 'mail', 'conversation', 'agent', 'monitor']);
const ONE_SHOT = new Set(['nats-provision', 'auth-migrate', 'mail-migrate', 'conversation-migrate', 'agent-migrate', 'monitor-migrate']);
const FORBIDDEN_SOURCES = [/docker\.sock$/, /^\/var\/run\/?$/, /^\/var\/lib\/jeeta-phone(\/|$)/, /^\/$/, /^\/proc(\/|$)/, /^\/sys(\/|$)/, /^\/etc\/?$/];

/** Every problem of a resolved configuration for one release; empty = the stack may start. */
export function checkComposeConfig(services: readonly ComposeServiceView[], m: ReleaseManifest | null): string[] {
  const problems: string[] = [];
  const names = new Set(services.map((s) => s.name));
  for (const required of [...COMPOSE_RELEASE_SERVICES, ...COMPOSE_PINNED_SERVICES]) {
    if (!names.has(required)) problems.push(`${required}: missing from the compose configuration`);
  }
  for (const s of services) {
    const at = `${s.name}:`;
    if (!/@sha256:[0-9a-f]{64}$/.test(s.image)) problems.push(`${at} image ${s.image} is not pinned by digest`);
    if (/[<>]/.test(s.image)) problems.push(`${at} image ${s.image} still holds a placeholder`);
    const expected = m !== null && (COMPOSE_RELEASE_SERVICES as readonly string[]).includes(s.name)
      ? digestRef(m.registry, s.name as (typeof COMPOSE_RELEASE_SERVICES)[number], m.images[s.name as (typeof COMPOSE_RELEASE_SERVICES)[number]])
      : null;
    if (expected !== null && s.image !== expected) problems.push(`${at} image ${s.image} is not the release's ${expected}`);
    if (s.privileged) problems.push(`${at} privileged`);
    if (s.networkMode === 'host' || s.pid === 'host') problems.push(`${at} shares the host's network or pid namespace`);
    if (s.capAdd.length > 0) problems.push(`${at} adds capabilities ${s.capAdd.join(',')}`);
    if (s.devices.length > 0) problems.push(`${at} maps devices ${s.devices.join(',')}`);
    for (const ip of s.publishedHostIps) if (ip !== '127.0.0.1') problems.push(`${at} publishes a port on "${ip || '0.0.0.0'}" (only 127.0.0.1 is allowed, spec §5.3)`);
    for (const src of s.volumeSources) if (FORBIDDEN_SOURCES.some((re) => re.test(src))) problems.push(`${at} mounts ${src}`);
    if (s.logging.driver !== 'json-file' || s.logging.maxSize !== '20m' || s.logging.maxFile !== '5') {
      problems.push(`${at} log limit is not json-file 5 × 20m (spec §9.7)`);
    }
    if (APP.has(s.name)) {
      if (!s.readOnly) problems.push(`${at} root file system is writable`);
      if (s.user === null || /^(0|root)(:|$)/.test(s.user)) problems.push(`${at} runs as root`);
      if (s.restart !== 'unless-stopped') problems.push(`${at} restart policy ${s.restart ?? 'none'} (want unless-stopped)`);
    }
    if (ONE_SHOT.has(s.name) && s.restart !== 'no') problems.push(`${at} one-shot step restarts (${s.restart ?? 'none'})`);
    if (s.name === 'cloudflared' && s.publishedHostIps.length > 0) problems.push(`${at} publishes a port (the tunnel connects outward only, spec §12.4)`);
    for (const [k, v] of Object.entries(s.environment)) if (looksLikeSecretKey(k)) problems.push(`${at} environment ${k} holds a secret value (${v.length} chars); use a *_FILE secret (D61)`);
  }
  return problems;
}

/** A key whose name says it holds a secret but is not a `*_FILE` path (D61: no environment variable holds a secret). */
export function looksLikeSecretKey(key: string): boolean {
  if (key.endsWith('_FILE')) return false;
  const parts = key.split('_');
  if (parts.some((p) => ['PASSWORD', 'PASSPHRASE', 'TOKEN', 'SECRET', 'APIKEY', 'CREDENTIALS'].includes(p))) return true;
  return parts.some((p, i) => p === 'API' && parts[i + 1] === 'KEY');
}
```

`v2/deploy/ops/src/domain/env-file.ts` (a template line `#KEY=` declares an optional key left unset — the convention of plan 05 C15 that plan 01c's `assertEnvParity` reads too):

```ts
// v2/deploy/ops/src/domain/env-file.ts — the machine's env files against a release's templates (spec §13.2 rule 10 at
// install time; contracts §9.3 "Env template", §9.5). Pure.
import { looksLikeSecretKey } from './compose';

const KEY_RE = /^[A-Z][A-Z0-9_]*$/;
/** `#KEY=` with nothing after it: an optional key the template declares and leaves unset (plan 05 C15, plan 01c X8). */
const DECLARED_UNSET_RE = /^#([A-Z][A-Z0-9_]*)=\s*$/;

export interface EnvTemplate { required: string[]; optional: string[] }

/** Keys of a `deploy/env/<name>.env.example`. Throws on a line that is neither KEY=value, `#KEY=`, a comment nor blank. */
export function parseEnvTemplate(text: string, label: string): EnvTemplate {
  const required: string[] = [];
  const optional: string[] = [];
  text.split(/\r?\n/).forEach((raw, i) => {
    const line = raw.trim();
    const declared = DECLARED_UNSET_RE.exec(line);
    if (declared?.[1] !== undefined) {
      optional.push(declared[1]);
      return;
    }
    if (line === '' || line.startsWith('#')) return;
    const key = line.slice(0, Math.max(0, line.indexOf('=')));
    if (!KEY_RE.test(key)) throw new Error(`${label}:${i + 1}: not a KEY=value line`);
    required.push(key);
  });
  return { required, optional };
}

/** Keys set in a machine env file (`/etc/jeeta/env/<name>.env`); the values are never returned (some name hosts). */
export function envFileKeys(text: string, label: string): string[] {
  return parseEnvTemplate(text, label).required;
}

export interface EnvDrift { file: string; missing: string[]; unknown: string[]; duplicated: string[]; secretLooking: string[] }

/** `missing` blocks an update (the new code would start without a setting it needs); `unknown` is reported only. */
export function compareEnv(file: string, template: EnvTemplate, actualKeys: readonly string[]): EnvDrift {
  const known = new Set([...template.required, ...template.optional]);
  const actual = new Set(actualKeys);
  return {
    file,
    missing: template.required.filter((k) => !actual.has(k)),
    unknown: [...actual].filter((k) => !known.has(k)),
    duplicated: actualKeys.filter((k, i) => actualKeys.indexOf(k) !== i),
    secretLooking: [...actual].filter(looksLikeSecretKey),
  };
}

export const driftBlocks = (d: EnvDrift): boolean => d.missing.length > 0 || d.duplicated.length > 0 || d.secretLooking.length > 0;
```

- [ ] **Step 4: Run them and see them pass**

Run: `pnpm --filter @jeeta/ops exec jest --config jest.config.cjs src/domain/compose.spec.ts src/domain/env-file.spec.ts && pnpm typecheck && pnpm lint`
Expected: `Tests: 22 passed, 22 total` (compose 18, env-file 4); type-check and lint silent.

- [ ] **Step 5: Commit**

```bash
cd ..
git add v2/deploy/ops/src/domain/compose.ts v2/deploy/ops/src/domain/compose.spec.ts v2/deploy/ops/src/domain/env-file.ts v2/deploy/ops/src/domain/env-file.spec.ts
git commit -m "feat(v2-ops): check the resolved compose configuration and the machine env files of a release"
cd v2
```

---

### Task 3: The secret files of the machine

Spec T18, §10.2 (a separate key per service: auth, mail, monitor seal; conversation and phone HMAC; "yalnız makinededir"; "kip 0400"; the adb key belongs to the secret package), §5.1 (breakglass seed root 0400, provisioner seed owned by uid 10200), §9.2 (one `DATABASE_URL` per service; the phone's points at `127.0.0.1:5440`), §9.5 (secrets `/etc/jeeta/secrets/<svc>/<name>`, owned by the service's uid), §6.5(i) (`/etc/jeeta/phone/secrets/{nats.nkey,database-url,secret-keys}` owned by `jeeta-phone`), D40 (key ring `<kid>:<base64 32 bytes>`), D61. One table, `SECRET_FILES`, names every secret file on the machine with its reader, scope and shape; the use cases of Task 12 generate, check and store them from it.

| Scope | When it must exist |
|---|---|
| `stack` | always (the compose stack, NATS, breakglass) |
| `phone` | once plan 05's phone host stack is installed (`/usr/local/bin/jeeta-phone` and the user `jeeta-phone` exist) |
| `backup` | once `/etc/jeeta/backup/backup.env` exists |

**Files:**
- Create: `v2/deploy/ops/src/domain/secrets.ts`
- Test: `v2/deploy/ops/src/domain/secrets.spec.ts`

**Interfaces:**
- Consumes: plan 01a — `DB_SERVICE_NAMES`, `NATS_USER_NAMES`, `DbServiceName`, `NatsUserName` (`@jeeta/contracts`).
- Produces: `type SecretOwner = { uid: number } | 'root' | 'jeeta-phone'`, `type SecretKind` (`nkey-seed` | `database-url` | `key-ring` | `password` | `provided`), `type SecretScope = 'stack' | 'phone' | 'backup'`, `interface SecretFileDef { id; path; owner; secret; scope }`, `SECRET_FILES`, `NATS_KEYS_DIR`, `SECRET_PACKAGE_PATHS`, `AGE_RECIPIENT_RE`, `databaseUrl(service, password, host)`, `passwordOfUrl(service, url)`, `contentProblem(def, content): string | null`, `interface FileFacts { uid; gid; mode; parentMode }`, `permissionProblem(def, facts, resolve): string | null`, `secretDir(path)`, `newKeyRing(todayIso, kidHex6, keyBase64)`.

- [ ] **Step 1: Write the failing test**

`v2/deploy/ops/src/domain/secrets.spec.ts`:

```ts
import { DB_SERVICE_NAMES, NATS_USER_NAMES } from '@jeeta/contracts';
import {
  AGE_RECIPIENT_RE, contentProblem, databaseUrl, newKeyRing, passwordOfUrl, permissionProblem, SECRET_FILES, SECRET_PACKAGE_PATHS, type SecretFileDef,
} from './secrets';

const def = (id: string): SecretFileDef => {
  const found = SECRET_FILES.find((s) => s.id === id);
  if (found === undefined) throw new Error(`no secret ${id}`);
  return found;
};
const PW = 'ab'.repeat(24);
const KEY = 'A'.repeat(43) + '=';
const resolve = (o: SecretFileDef['owner']): number => (o === 'root' ? 0 : o === 'jeeta-phone' ? 998 : o.uid);

describe('secret files (spec §10.2, D40, D61)', () => {
  it('has one nkey seed per NATS user and one URL per database service, each once', () => {
    const seeds = SECRET_FILES.flatMap((s) => (s.secret.kind === 'nkey-seed' ? [s.secret.user] : []));
    expect([...seeds].sort()).toEqual([...NATS_USER_NAMES].sort());
    const urls = SECRET_FILES.flatMap((s) => (s.secret.kind === 'database-url' ? [s.secret.service] : []));
    expect([...urls].sort()).toEqual([...DB_SERVICE_NAMES].sort());
    expect(new Set(SECRET_FILES.map((s) => s.path)).size).toBe(SECRET_FILES.length);
  });
  it('keeps the compose secret paths of contracts §9.5', () => {
    expect(def('mail/secret_keys').path).toBe('/etc/jeeta/secrets/mail/secret_keys');
    expect(def('mail/secret_keys').owner).toEqual({ uid: 10120 });
    expect(def('nats/provisioner').owner).toEqual({ uid: 10200 });
    expect(def('breakglass').path).toBe('/etc/jeeta/breakglass.nk');
  });
  it('checks the content without echoing it', () => {
    expect(contentProblem(def('auth/nats_seed'), 'SU' + 'A'.repeat(56))).toBeNull();
    expect(contentProblem(def('auth/nats_seed'), 'UA' + 'A'.repeat(56))).toBe('not an nkey user seed');
    expect(contentProblem(def('auth/database_url'), databaseUrl('auth', PW, 'compose'))).toBeNull();
    expect(contentProblem(def('auth/database_url'), databaseUrl('mail', PW, 'compose'))).toMatch(/v2_auth/);
    expect(contentProblem(def('phone/database-url'), databaseUrl('phone', PW, 'host'))).toBeNull();
    expect(contentProblem(def('auth/secret_keys'), `k20261003-abcdef:${KEY}`)).toBeNull();
    expect(contentProblem(def('auth/secret_keys'), `K1:${KEY}`)).toMatch(/key ring/);
    expect(contentProblem(def('agent/anthropic_api_key'), 'short')).toBe('shorter than 20 characters');
    expect(contentProblem(def('postgres/password'), `${PW}\n${PW}`)).toBe('more than one line');
    expect(contentProblem(def('postgres/password'), '')).toBe('empty');
  });
  it('wants 0400, the reader as owner, and a closed parent directory', () => {
    const facts = { uid: 10120, gid: 10120, mode: 0o100400, parentMode: 0o40700 };
    expect(permissionProblem(def('mail/secret_keys'), facts, resolve)).toBeNull();
    expect(permissionProblem(def('mail/secret_keys'), { ...facts, mode: 0o100440 }, resolve)).toBe('mode 0440 (want 0400)');
    expect(permissionProblem(def('mail/secret_keys'), { ...facts, uid: 0 }, resolve)).toBe('owner uid 0 (want 10120)');
    expect(permissionProblem(def('mail/secret_keys'), { ...facts, parentMode: 0o40755 }, resolve)).toBe('parent directory is readable by others');
    expect(permissionProblem(def('breakglass'), { uid: 0, gid: 0, mode: 0o100400, parentMode: 0o40755 }, resolve)).toBeNull();
  });
  it('makes key rings parseKeyRing accepts and reads the password back out of a URL', () => {
    expect(newKeyRing('2026-10-03T00:00:00.000Z', 'a1b2c3', KEY)).toBe(`k20261003-a1b2c3:${KEY}`);
    expect(() => newKeyRing('2026-10-03T00:00:00.000Z', 'xyz', KEY)).toThrow('6 hex');
    expect(passwordOfUrl('monitor', databaseUrl('monitor', PW, 'compose'))).toBe(PW);
    expect(AGE_RECIPIENT_RE.test('age1' + 'q'.repeat(58))).toBe(true);
    expect(AGE_RECIPIENT_RE.test('age1' + 'b'.repeat(58))).toBe(false);
  });
  it('packages the machine configuration and the adb key, never evidence or the NATS store (spec §10.2, §12.6)', () => {
    expect([...SECRET_PACKAGE_PATHS]).toEqual(['/etc/jeeta', '/var/lib/jeeta-phone/home/.android']);
    expect(SECRET_PACKAGE_PATHS.some((p) => p.includes('evidence') || p.includes('nats-data'))).toBe(false);
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run: `pnpm --filter @jeeta/ops exec jest --config jest.config.cjs src/domain/secrets.spec.ts`
Expected: FAIL — `Cannot find module './secrets' from 'src/domain/secrets.spec.ts'`.

- [ ] **Step 3: Implement**

`v2/deploy/ops/src/domain/secrets.ts` (the uids are contracts §9.5's table: gateway 10100, auth 10110, mail 10120, conversation 10140, agent 10150, monitor 10160, `nats-provision` 10200; `postgres:16.15-alpine` runs as 70; plan 04's `cloudflared` as 65532):

```ts
// v2/deploy/ops/src/domain/secrets.ts — the machine's secret files (spec T18, §10.2; contracts §5.1, §9.2, §9.3, §9.5,
// §6.5(i), D40, D61). Every secret is a file, mode 0400, owned by the one user that reads it; none is in the
// repository, not even encrypted. Pure.
import type { DbServiceName, NatsUserName } from '@jeeta/contracts';

/** `root` and `jeeta-phone` are resolved to numbers on the machine; container users are fixed uids (contracts §9.5). */
export type SecretOwner = { uid: number } | 'root' | 'jeeta-phone';
export type SecretKind =
  | { kind: 'nkey-seed'; user: NatsUserName }
  | { kind: 'database-url'; service: DbServiceName; host: 'compose' | 'host' }
  | { kind: 'key-ring' }
  | { kind: 'password' }
  /** Typed in by the operator with `jeeta-ops secrets put <id>` (never generated, never printed). */
  | { kind: 'provided'; minLength: number };
/** When a secret must exist: always, only once the phone host stack is installed, or only once backups are set up. */
export type SecretScope = 'stack' | 'phone' | 'backup';

export interface SecretFileDef { id: string; path: string; owner: SecretOwner; secret: SecretKind; scope: SecretScope }

const svc = (name: string, uid: number, file: string, secret: SecretKind): SecretFileDef => ({
  id: `${name}/${file}`, path: `/etc/jeeta/secrets/${name}/${file}`, owner: { uid }, secret, scope: 'stack',
});

/** Every secret file of v2 on the machine. The compose secrets keep the §9.5 names (`/etc/jeeta/secrets/<svc>/<name>`). */
export const SECRET_FILES: readonly SecretFileDef[] = [
  svc('gateway', 10100, 'nats_seed', { kind: 'nkey-seed', user: 'gateway' }),
  svc('auth', 10110, 'nats_seed', { kind: 'nkey-seed', user: 'auth' }),
  svc('auth', 10110, 'database_url', { kind: 'database-url', service: 'auth', host: 'compose' }),
  svc('auth', 10110, 'secret_keys', { kind: 'key-ring' }),
  svc('auth', 10110, 'seed_operator_password', { kind: 'provided', minLength: 12 }),
  svc('mail', 10120, 'nats_seed', { kind: 'nkey-seed', user: 'mail' }),
  svc('mail', 10120, 'database_url', { kind: 'database-url', service: 'mail', host: 'compose' }),
  svc('mail', 10120, 'secret_keys', { kind: 'key-ring' }),
  svc('conversation', 10140, 'nats_seed', { kind: 'nkey-seed', user: 'conversation' }),
  svc('conversation', 10140, 'database_url', { kind: 'database-url', service: 'conversation', host: 'compose' }),
  svc('conversation', 10140, 'secret_keys', { kind: 'key-ring' }),
  svc('agent', 10150, 'nats_seed', { kind: 'nkey-seed', user: 'agent' }),
  svc('agent', 10150, 'database_url', { kind: 'database-url', service: 'agent', host: 'compose' }),
  svc('agent', 10150, 'anthropic_api_key', { kind: 'provided', minLength: 20 }),
  svc('monitor', 10160, 'nats_seed', { kind: 'nkey-seed', user: 'monitor' }),
  svc('monitor', 10160, 'database_url', { kind: 'database-url', service: 'monitor', host: 'compose' }),
  svc('monitor', 10160, 'secret_keys', { kind: 'key-ring' }),
  svc('postgres', 70, 'password', { kind: 'password' }),          // the cluster superuser (postgres:16.15-alpine runs as uid 70)
  svc('cloudflared', 65532, 'tunnel_token', { kind: 'provided', minLength: 40 }),
  { id: 'nats/provisioner', path: '/etc/jeeta/nats/provisioner.nk', owner: { uid: 10200 }, secret: { kind: 'nkey-seed', user: 'provisioner' }, scope: 'stack' },
  { id: 'breakglass', path: '/etc/jeeta/breakglass.nk', owner: 'root', secret: { kind: 'nkey-seed', user: 'breakglass' }, scope: 'stack' },
  { id: 'phone/nats.nkey', path: '/etc/jeeta/phone/secrets/nats.nkey', owner: 'jeeta-phone', secret: { kind: 'nkey-seed', user: 'phone' }, scope: 'phone' },
  { id: 'phone/database-url', path: '/etc/jeeta/phone/secrets/database-url', owner: 'jeeta-phone', secret: { kind: 'database-url', service: 'phone', host: 'host' }, scope: 'phone' },
  { id: 'phone/secret-keys', path: '/etc/jeeta/phone/secrets/secret-keys', owner: 'jeeta-phone', secret: { kind: 'key-ring' }, scope: 'phone' },
  { id: 'backup/restic-password', path: '/etc/jeeta/backup/restic-password', owner: 'root', secret: { kind: 'provided', minLength: 24 }, scope: 'backup' },
  { id: 'backup/s3-access-key-id', path: '/etc/jeeta/backup/s3-access-key-id', owner: 'root', secret: { kind: 'provided', minLength: 8 }, scope: 'backup' },
  { id: 'backup/s3-secret-access-key', path: '/etc/jeeta/backup/s3-secret-access-key', owner: 'root', secret: { kind: 'provided', minLength: 16 }, scope: 'backup' },
];

/** The nkey seeds `keygen` writes (contracts §5.1): one per NATS user, root 0400, the source of every copy above. */
export const NATS_KEYS_DIR = '/etc/jeeta/nats/keys' as const;
/** Everything the age-encrypted secret package holds (spec §10.2: the whole machine config, the adb key included). */
export const SECRET_PACKAGE_PATHS = ['/etc/jeeta', '/var/lib/jeeta-phone/home/.android'] as const;

const NKEY_SEED_RE = /^SU[A-Z2-7]{56}$/;
const KEY_RING_RE = /^[a-z0-9-]{1,32}:[A-Za-z0-9+/]{43}=(?:,[a-z0-9-]{1,32}:[A-Za-z0-9+/]{43}=)*$/;
const PASSWORD_RE = /^[0-9a-f]{48}$/;
/** The age X25519 recipient of the owner's offline key (bech32, 62 characters). */
export const AGE_RECIPIENT_RE = /^age1[qpzry9x8gf2tvdw0s3jn54khce6mua7l]{58}$/;

export const databaseUrl = (service: DbServiceName, password: string, host: 'compose' | 'host'): string =>
  `postgresql://v2_${service}:${password}@${host === 'compose' ? 'postgres:5432' : '127.0.0.1:5440'}/v2_${service}`;
/** The role password inside a database-url file (the bootstrap SQL needs it, contracts §11 b.7). */
export function passwordOfUrl(service: DbServiceName, url: string): string | null {
  const m = new RegExp(`^postgresql://v2_${service}:([0-9a-f]{48})@(?:postgres:5432|127\\.0\\.0\\.1:5440)/v2_${service}$`).exec(url);
  return m?.[1] ?? null;
}

/** The content rule of one secret (the content itself is never logged or returned). */
export function contentProblem(def: SecretFileDef, content: string): string | null {
  const s = def.secret;
  if (content.length === 0) return 'empty';
  if (/[\r\n]/.test(content)) return 'more than one line';
  switch (s.kind) {
    case 'nkey-seed': return NKEY_SEED_RE.test(content) ? null : 'not an nkey user seed';
    case 'database-url': return passwordOfUrl(s.service, content) === null ? `not the v2_${s.service} URL for the ${s.host}` : null;
    case 'key-ring': return KEY_RING_RE.test(content) ? null : 'not a key ring <kid>:<base64 32 bytes>[,…] (D40)';
    case 'password': return PASSWORD_RE.test(content) ? null : 'not a generated password';
    case 'provided': return content.length >= s.minLength ? null : `shorter than ${s.minLength} characters`;
  }
}

export interface FileFacts { uid: number; gid: number; mode: number; parentMode: number }
/** Owner and mode rule: 0400, owned by the reader, parent directory closed to others (spec §10.2, D61). */
export function permissionProblem(def: SecretFileDef, facts: FileFacts, resolve: (o: SecretOwner) => number): string | null {
  const uid = resolve(def.owner);
  if ((facts.mode & 0o777) !== 0o400) return `mode ${(facts.mode & 0o777).toString(8).padStart(4, '0')} (want 0400)`;
  if (facts.uid !== uid) return `owner uid ${facts.uid} (want ${uid})`;
  if ((facts.parentMode & 0o077) !== 0 && def.path !== '/etc/jeeta/breakglass.nk' && def.path !== '/etc/jeeta/nats/provisioner.nk') {
    return 'parent directory is readable by others';
  }
  return null;
}

/** The directory of a secret file, with its mode and owner (`reader` = the secret's own owner): a per-service directory
 *  is closed to everyone else (0700); /etc/jeeta and /etc/jeeta/nats stay 0755 (nats.conf holds public keys only). */
export function secretDir(path: string): { path: string; mode: number; owner: 'reader' | 'root' | 'jeeta-phone' } {
  const dir = path.slice(0, path.lastIndexOf('/'));
  if (dir.startsWith('/etc/jeeta/secrets/')) return { path: dir, mode: 0o700, owner: 'reader' };
  if (dir === '/etc/jeeta/phone/secrets') return { path: dir, mode: 0o700, owner: 'jeeta-phone' };
  if (dir === '/etc/jeeta/backup') return { path: dir, mode: 0o700, owner: 'root' };
  return { path: dir, mode: 0o755, owner: 'root' };
}

/** A new key ring: one 32-byte key, kid `k<YYYYMMDD>-<6 hex>` (D40; `parseKeyRing` accepts /^[a-z0-9-]{1,32}$/). */
export function newKeyRing(todayIso: string, kidHex6: string, keyBase64: string): string {
  if (!/^[0-9a-f]{6}$/.test(kidHex6)) throw new Error('kid suffix must be 6 hex characters');
  if (!/^[A-Za-z0-9+/]{43}=$/.test(keyBase64)) throw new Error('key must be the base64 of 32 bytes');
  return `k${todayIso.slice(0, 10).replace(/-/g, '')}-${kidHex6}:${keyBase64}`;
}
```

- [ ] **Step 4: Run it and see it pass**

Run: `pnpm --filter @jeeta/ops exec jest --config jest.config.cjs src/domain/secrets.spec.ts && pnpm typecheck && pnpm lint`
Expected: `Tests: 6 passed, 6 total`; type-check and lint silent.

- [ ] **Step 5: Commit**

```bash
cd ..
git add v2/deploy/ops/src/domain/secrets.ts v2/deploy/ops/src/domain/secrets.spec.ts
git commit -m "feat(v2-ops): describe every secret file of the machine with its reader, scope and shape"
cd v2
```

---

### Task 4: Backup rules, host-job status files and the disk budget

Spec T19, §12.6 (hourly physical + daily logical, restic off-site, retention 48/30/12, backups at most 12 months — §10.4), §10.4 (the erasure log on its own path, never forgotten), §9.7 (the disk budget; ≥ 95 % the non-essential writers stop; staged backups deleted after the off-site copy); contracts §9.4 (`HostJobStatusSchema`, `HOST_JOB_RULES`, status written at the start and at the end) with R6–R8. The pure half of every host job: how a staged file is named, when a writer must refuse, when the daily prune runs, how a status file moves, and what the disk may hold.

**Files:**
- Create: `v2/deploy/ops/src/domain/backup-rules.ts`, `v2/deploy/ops/src/domain/host-job.ts`, `v2/deploy/ops/src/domain/disk-budget.ts`
- Test: `v2/deploy/ops/src/domain/backup-rules.spec.ts`, `v2/deploy/ops/src/domain/host-job.spec.ts`, `v2/deploy/ops/src/domain/disk-budget.spec.ts`

**Interfaces:**
- Consumes: plan 01a — `HostJobStatusSchema`, `HostJobName`, `HostJobStatus`, `HOST_JOB_RULES` (`@jeeta/contracts`, contracts §9.4).
- Produces (`backup-rules.ts`): `BACKUP_TAGS { physical, logical, secrets, erasureLog }`, `SNAPSHOT_FILES`, `DATA_RETENTION`, `SECRETS_RETENTION`, `DISK_REFUSE_PCT = 95`, `STAGING_MAX_BYTES`, `OFFSITE_MAX_AGE_MS`, `DRILL_FREE_FACTOR`, `DRILL_FREE_EXTRA_BYTES`, `DRILL_PG_READY_MS`, `type StagedKind`, `stamp(iso)`, `stampToResticTime(stamp)`, `stampToIso(stamp)`, `STAGED_EXT`, `stagedPath(root, kind, stamp)`, `stagedStamps(kind, names)`, `interface DiskUsage { usedPct; freeBytes }`, `refuseWrite(disk, neededBytes, stagingBytes)`, `shouldPrune(lastPruneIso, nowIso)`, `CLUSTER_DATABASES`.
- Produces (`host-job.ts`): `HOST_JOB_ERROR_CODES`, `type HostJobErrorCode`, `type JobOutcome = { ok: true; counts? } | { ok: false; code; counts? }`, `startedStatus(prev, job, nowIso)`, `finishedStatus(prev, job, nowIso, outcome)`, `hostJobFile(dir, job)`.
- Produces (`disk-budget.ts`): `interface BudgetItem`, `DISK_BUDGET`, `CONTAINER_LOG_BUDGET_BYTES`, `DISK_P2_PCT`, `DISK_P1_PCT`, `interface BudgetReading`, `interface BudgetLine`, `evaluateDiskBudget(readings, containerLogs)`, `formatBudget(lines, usedPct)`.

- [ ] **Step 1: Write the failing tests**

`v2/deploy/ops/src/domain/backup-rules.spec.ts`:

```ts
import { DISK_REFUSE_PCT, refuseWrite, shouldPrune, stagedPath, stagedStamps, stamp, stampToIso, stampToResticTime, STAGING_MAX_BYTES } from './backup-rules';

describe('backup naming and disk rules (spec §9.7, §12.6)', () => {
  it('stamps are UTC seconds and round-trip', () => {
    expect(stamp('2026-10-03T04:05:06.789Z')).toBe('20261003T040506Z');
    expect(stampToResticTime('20261003T040506Z')).toBe('2026-10-03 04:05:06');
    expect(stampToIso('20261003T040506Z')).toBe('2026-10-03T04:05:06.000Z');
    expect(() => stampToResticTime('2026-10-03')).toThrow('not a backup stamp');
  });
  it('lists only complete staged entries, oldest first', () => {
    expect(stagedStamps('physical', ['20261003T050000Z.tar', '20261003T040000Z.tar', '20261003T060000Z.tar.partial', 'x'])).toEqual(['20261003T040000Z', '20261003T050000Z']);
    expect(stagedStamps('logical', ['20261003T023500Z.tar', '20261003T023500Z.tar.partial'])).toEqual(['20261003T023500Z']);
    expect(stagedStamps('secrets', ['20261003T023500Z.tar.age', '20261003T023500Z.tar'])).toEqual(['20261003T023500Z']);
    expect(stagedPath('/s', 'secrets', '20261003T023500Z')).toBe('/s/secrets/20261003T023500Z.tar.age');
  });
  it('refuses at 95 % use, when staging would overflow, and when the output does not fit', () => {
    expect(refuseWrite({ usedPct: DISK_REFUSE_PCT, freeBytes: 1e12 }, 1, 0)).toBe('DISK_CRITICAL');
    expect(refuseWrite({ usedPct: 50, freeBytes: 1e12 }, 2, STAGING_MAX_BYTES - 1)).toBe('STAGING_FULL');
    expect(refuseWrite({ usedPct: 50, freeBytes: 10 }, 11, 0)).toBe('DISK_LOW');
    expect(refuseWrite({ usedPct: 94.9, freeBytes: 1e12 }, 1e9, 0)).toBeNull();
  });
  it('prunes once per UTC day from 03:00', () => {
    expect(shouldPrune(null, '2026-10-03T02:59:59.000Z')).toBe(false);
    expect(shouldPrune(null, '2026-10-03T03:20:00.000Z')).toBe(true);
    expect(shouldPrune('2026-10-03T03:20:00.000Z', '2026-10-03T04:20:00.000Z')).toBe(false);
    expect(shouldPrune('2026-10-02T03:20:00.000Z', '2026-10-03T03:20:00.000Z')).toBe(true);
  });
});
```

`v2/deploy/ops/src/domain/host-job.spec.ts`:

```ts
import { HOST_JOB_RULES, HostJobStatusSchema } from '@jeeta/contracts';
import { finishedStatus, HOST_JOB_ERROR_CODES, hostJobFile, startedStatus } from './host-job';

const T0 = '2026-10-03T04:05:00.000Z';
const T1 = '2026-10-03T04:06:10.000Z';

describe('host job status files (contracts §9.4)', () => {
  it('a first run shows a start and no finish, then a success', () => {
    const s = startedStatus(null, 'backup-physical', T0);
    expect(s).toEqual({ v: 1, job: 'backup-physical', lastStartAt: T0, lastFinishAt: null, lastOkAt: null, lastErrorCode: null, counts: {} });
    const f = finishedStatus(s, 'backup-physical', T1, { ok: true, counts: { bytes: 4096 } });
    expect(f).toMatchObject({ lastStartAt: T0, lastFinishAt: T1, lastOkAt: T1, lastErrorCode: null, counts: { bytes: 4096 } });
  });
  it('a failure keeps the last success and names the code; the next success clears it', () => {
    const ok = finishedStatus(startedStatus(null, 'backup-offsite', T0), 'backup-offsite', T0, { ok: true });
    const failed = finishedStatus(startedStatus(ok, 'backup-offsite', T1), 'backup-offsite', T1, { ok: false, code: 'RESTIC_FAILED' });
    expect(failed).toMatchObject({ lastOkAt: T0, lastFinishAt: T1, lastErrorCode: 'RESTIC_FAILED' });
    expect(finishedStatus(failed, 'backup-offsite', T1, { ok: true }).lastErrorCode).toBeNull();
  });
  it('every code fits the contract and every job has its expectation', () => {
    for (const code of HOST_JOB_ERROR_CODES) {
      expect(HostJobStatusSchema.safeParse({ v: 1, job: 'restore-drill', lastStartAt: T0, lastFinishAt: T1, lastOkAt: null, lastErrorCode: code, counts: {} }).success).toBe(true);
    }
    expect(Object.keys(HOST_JOB_RULES)).toContain('erasure-log-ship');
    expect(hostJobFile('/var/lib/jeeta/jobs', 'migrate-auth')).toBe('/var/lib/jeeta/jobs/migrate-auth.json');
  });
});
```

`v2/deploy/ops/src/domain/disk-budget.spec.ts`:

```ts
import { CONTAINER_LOG_BUDGET_BYTES, DISK_BUDGET, evaluateDiskBudget, formatBudget } from './disk-budget';

describe('disk budget (spec §9.7)', () => {
  it('carries the spec numbers: JetStream 5 GB, evidence 10 GB, logs 5 × 20 MB per container', () => {
    expect(DISK_BUDGET.find((b) => b.id === 'jetstream')?.budgetBytes).toBe(5 * 1024 ** 3);
    expect(DISK_BUDGET.find((b) => b.id === 'evidence')?.budgetBytes).toBe(10 * 1024 ** 3);
    expect(CONTAINER_LOG_BUDGET_BYTES).toBe(100 * 1024 ** 2);
  });
  it('marks what is over and prints one line per item plus the disk tone', () => {
    const lines = evaluateDiskBudget([{ id: 'jetstream', bytes: 6 * 1024 ** 3 }, { id: 'evidence', bytes: null }],
      [{ container: 'jeeta-v2-mail-1', bytes: CONTAINER_LOG_BUDGET_BYTES + 1 }, { container: 'jeeta-v2-auth-1', bytes: 1024 }]);
    expect(lines.filter((l) => l.over).map((l) => l.id)).toEqual(['jetstream', 'container-logs:jeeta-v2-mail-1']);
    const text = formatBudget(lines, 91.2);
    expect(text).toMatch(/^jetstream\s+6\.0 GiB \/\s+5\.0 GiB {2}OVER$/m);
    expect(text).toMatch(/^disk 91\.2 % used \(P1\)$/m);
  });
});
```

- [ ] **Step 2: Run them and see them fail**

Run: `pnpm --filter @jeeta/ops exec jest --config jest.config.cjs src/domain/backup-rules.spec.ts src/domain/host-job.spec.ts src/domain/disk-budget.spec.ts`
Expected: FAIL — `Cannot find module './backup-rules'`, `Cannot find module './host-job'`, `Cannot find module './disk-budget'` (3 suites failed).

- [ ] **Step 3: Implement**

`v2/deploy/ops/src/domain/backup-rules.ts`:

```ts
// v2/deploy/ops/src/domain/backup-rules.ts — backups, off-site copies, the restore drill and the disk rules they obey
// (spec T19, §12.6, §9.7, §10.4; contracts §9.4). Pure.

/** Restic tags, one per kind of snapshot (R7). */
export const BACKUP_TAGS = {
  physical: 'jeeta-physical',
  logical: 'jeeta-logical',
  secrets: 'jeeta-secrets',
  erasureLog: 'jeeta-erasure-log',
} as const;
/** The file name inside each snapshot (`restic backup --stdin --stdin-filename`). */
export const SNAPSHOT_FILES = {
  physical: 'physical.tar',     // pg_basebackup -Ft -X fetch: the whole cluster, WAL included (spec T19)
  logical: 'logical.tar',       // one pg_dump -Fc per database, tarred
  secrets: 'secrets.tar.age',   // /etc/jeeta + the adb key, encrypted to the owner's offline age recipient (spec §10.2)
  erasureLog: 'erasure-log.jsonl',
} as const;

/** Spec §12.6: "saklama politikası saatlik 48, günlük 30, aylık 12" (backups live at most 12 months, spec §10.4). */
export const DATA_RETENTION = ['--keep-hourly', '48', '--keep-daily', '30', '--keep-monthly', '12'] as const;
/** Decided: the secret package is small and changes rarely. */
export const SECRETS_RETENTION = ['--keep-last', '10', '--keep-monthly', '12'] as const;
/** The erasure log lives in its own repository and is never forgotten (spec §10.4 "süresiz", "ayrı bir yol"). */

/** Spec §9.7: at ≥ 95 % disk use the non-essential writers stop; backups are one. */
export const DISK_REFUSE_PCT = 95 as const;
/** Decided: the staging directory holds what offsite has not uploaded yet; beyond this the physical job refuses. */
export const STAGING_MAX_BYTES = 8 * 1024 ** 3;
/** Decided: offsite fails when the newest off-site physical snapshot is older than two hourly cadences. */
export const OFFSITE_MAX_AGE_MS = 2 * 3_600_000;
/** Decided: the drill needs the restored cluster twice (the tar and the data directory) plus 1 GiB. */
export const DRILL_FREE_FACTOR = 2 as const;
export const DRILL_FREE_EXTRA_BYTES = 1024 ** 3;
/** Decided: the drill's Postgres must accept connections within this time. */
export const DRILL_PG_READY_MS = 300_000;

export type StagedKind = 'physical' | 'logical' | 'secrets';
const STAMP_RE = /^(\d{8}T\d{6}Z)$/;

/** `20261003T040500Z` from an ISO time (UTC, second precision). */
export function stamp(iso: string): string {
  return iso.slice(0, 19).replace(/[-:]/g, '') + 'Z';
}
/** The ISO time of a stamp (`restic backup --time` takes "YYYY-MM-DD HH:MM:SS", UTC in the restic container). */
export function stampToResticTime(s: string): string {
  if (!STAMP_RE.test(s)) throw new Error(`not a backup stamp: ${s}`);
  return `${s.slice(0, 4)}-${s.slice(4, 6)}-${s.slice(6, 8)} ${s.slice(9, 11)}:${s.slice(11, 13)}:${s.slice(13, 15)}`;
}
export const stampToIso = (s: string): string => `${stampToResticTime(s).replace(' ', 'T')}.000Z`;

/** Staging layout: one complete file per run, `<root>/<kind>/<stamp>.<ext>`; a run writes `<file>.partial` and renames. */
export const STAGED_EXT: Readonly<Record<StagedKind, string>> = { physical: 'tar', logical: 'tar', secrets: 'tar.age' };
export const stagedPath = (root: string, kind: StagedKind, s: string): string => `${root}/${kind}/${s}.${STAGED_EXT[kind]}`;
/** The stamps of complete staged files of one kind, oldest first (`.partial` files are a run in progress). */
export function stagedStamps(kind: StagedKind, names: readonly string[]): string[] {
  const ext = STAGED_EXT[kind].replace('.', '\\.');
  const re = new RegExp(`^(\\d{8}T\\d{6}Z)\\.${ext}$`);
  return names.flatMap((n) => { const m = re.exec(n); return m?.[1] !== undefined ? [m[1]] : []; }).sort();
}

export interface DiskUsage { usedPct: number; freeBytes: number }
/** Why a backup writer must not start, or null. */
export function refuseWrite(disk: DiskUsage, neededBytes: number, stagingBytes: number): 'DISK_CRITICAL' | 'DISK_LOW' | 'STAGING_FULL' | null {
  if (disk.usedPct >= DISK_REFUSE_PCT) return 'DISK_CRITICAL';
  if (stagingBytes + neededBytes > STAGING_MAX_BYTES) return 'STAGING_FULL';
  if (disk.freeBytes < neededBytes) return 'DISK_LOW';
  return null;
}

/** Prune once per UTC day, at the first offsite run at or after 03:00 (decided: prune rewrites packs and is slow). */
export function shouldPrune(lastPruneIso: string | null, nowIso: string): boolean {
  if (Number(nowIso.slice(11, 13)) < 3) return false;
  return lastPruneIso === null || lastPruneIso.slice(0, 10) !== nowIso.slice(0, 10);
}

/** The six databases of the one cluster (spec §11.1); a drill that finds fewer has failed. */
export const CLUSTER_DATABASES = ['v2_auth', 'v2_mail', 'v2_conversation', 'v2_agent', 'v2_phone', 'v2_monitor'] as const;
```

`v2/deploy/ops/src/domain/host-job.ts`:

```ts
// v2/deploy/ops/src/domain/host-job.ts — the status files of the host jobs (contracts §9.4, D231): written at the start
// and at the end of every run, read by the monitor's `monitor.host-job:<job>`. Pure.
import { HostJobStatusSchema, type HostJobName, type HostJobStatus } from '@jeeta/contracts';

/** R6: the `lastErrorCode` vocabulary of the host jobs (contracts §9.4 allows `^[A-Z][A-Z0-9_]{0,79}$`). */
export const HOST_JOB_ERROR_CODES = [
  'DISK_CRITICAL',          // the disk is ≥ 95 % full: non-essential writers stop (spec §9.7)
  'DISK_LOW',               // not enough free space for this run's output
  'STAGING_FULL',           // the backup staging directory is over its budget (offsite has not drained it)
  'PG_UNREACHABLE',         // the postgres container is not running
  'PG_BASEBACKUP_FAILED',
  'PG_DUMP_FAILED',
  'SECRETS_BUNDLE_FAILED',  // tar or age failed, or no age recipient is configured
  'RESTIC_FAILED',
  'OFFSITE_STALE',          // the newest off-site physical snapshot is older than OFFSITE_MAX_AGE_MS
  'ERASURE_LOG_UNREADABLE',
  'DRILL_NO_SNAPSHOT',
  'DRILL_RESTORE_FAILED',
  'DRILL_VERIFY_FAILED',
  'DRILL_RESTORE_HOLD_FAILED',
  'MIGRATE_FAILED',
  'PROVISION_FAILED',
  'NOT_CONFIGURED',         // /etc/jeeta/backup/backup.env or a backup credential is missing
  'UNEXPECTED',             // the job threw; the journal of its unit has the stack
] as const;
export type HostJobErrorCode = (typeof HOST_JOB_ERROR_CODES)[number];

export type JobOutcome = { ok: true; counts?: Record<string, number> } | { ok: false; code: HostJobErrorCode; counts?: Record<string, number> };

const empty = (job: HostJobName): HostJobStatus => ({
  v: 1, job, lastStartAt: null, lastFinishAt: null, lastOkAt: null, lastErrorCode: null, counts: {},
});

/** At the start of a run: only lastStartAt moves (lastFinishAt stays, so a run in progress is visible). */
export function startedStatus(prev: HostJobStatus | null, job: HostJobName, nowIso: string): HostJobStatus {
  return HostJobStatusSchema.parse({ ...(prev ?? empty(job)), job, lastStartAt: nowIso });
}

/** At the end of a run. A success clears the error; a failure keeps the last success time. */
export function finishedStatus(prev: HostJobStatus | null, job: HostJobName, nowIso: string, outcome: JobOutcome): HostJobStatus {
  const base = prev ?? empty(job);
  return HostJobStatusSchema.parse({
    ...base,
    job,
    lastStartAt: base.lastStartAt ?? nowIso,
    lastFinishAt: nowIso,
    lastOkAt: outcome.ok ? nowIso : base.lastOkAt,
    lastErrorCode: outcome.ok ? null : outcome.code,
    counts: outcome.counts ?? {},
  });
}

/** The file of one job in the host directory (contracts §9.4: `/var/lib/jeeta/jobs/<job>.json`). */
export const hostJobFile = (dir: string, job: HostJobName): string => `${dir}/${job}.json`;
```

`v2/deploy/ops/src/domain/disk-budget.ts`:

```ts
// v2/deploy/ops/src/domain/disk-budget.ts — spec §9.7 "Disk bütçesi (hepsi tek diski paylaşır)": what may grow on the
// one disk and how far. The monitor raises P2 at 80 % and P1 at 90 % (plan 03); this is the operator's view of who
// uses the space (`jeeta-ops disk-budget`). Pure.
import { STAGING_MAX_BYTES } from './backup-rules';

const MiB = 1024 ** 2;
const GiB = 1024 ** 3;

export interface BudgetItem { id: string; path: string; budgetBytes: number | null; source: string }

/** The budget table. `null` = reported, not capped (the databases grow with the business). */
export const DISK_BUDGET: readonly BudgetItem[] = [
  { id: 'container-logs', path: '/var/lib/docker/containers', budgetBytes: null, source: 'spec §9.7: 5 × 20 MB per container (checked per container below)' },
  { id: 'jetstream', path: '/var/lib/docker/volumes/jeeta-v2_nats-data/_data', budgetBytes: 5 * GiB, source: 'spec §9.7, contracts §5.1 max_file_store 5GB' },
  { id: 'evidence', path: '/var/lib/jeeta-phone/evidence', budgetBytes: 10 * GiB, source: 'spec §7.5, §9.7: 10 GB, 30 days' },
  { id: 'backup-staging', path: '/var/lib/jeeta/backup/staging', budgetBytes: STAGING_MAX_BYTES, source: 'spec §9.7: deleted after the off-site copy' },
  { id: 'journal', path: '/var/log/journal', budgetBytes: GiB, source: 'R8: journald SystemMaxUse=1G' },
  { id: 'restic-cache', path: '/var/lib/jeeta/backup/restic-cache', budgetBytes: 2 * GiB, source: 'decided: restic cache' },
  { id: 'postgres', path: '/var/lib/docker/volumes/jeeta-v2_pg-data/_data', budgetBytes: null, source: 'grows with the data' },
];
/** Docker's json-file `max-size: 20m` is 20 MiB; five files per container (contracts §9.5). */
export const CONTAINER_LOG_BUDGET_BYTES = 5 * 20 * MiB;
export const DISK_P2_PCT = 80;
export const DISK_P1_PCT = 90;

export interface BudgetReading { id: string; bytes: number | null }
export interface BudgetLine { id: string; path: string; bytes: number | null; budgetBytes: number | null; over: boolean }

export function evaluateDiskBudget(readings: readonly BudgetReading[], containerLogs: ReadonlyArray<{ container: string; bytes: number }>): BudgetLine[] {
  const lines: BudgetLine[] = DISK_BUDGET.filter((b) => b.id !== 'container-logs').map((b) => {
    const bytes = readings.find((r) => r.id === b.id)?.bytes ?? null;
    return { id: b.id, path: b.path, bytes, budgetBytes: b.budgetBytes, over: bytes !== null && b.budgetBytes !== null && bytes > b.budgetBytes };
  });
  for (const c of containerLogs) {
    lines.push({
      id: `container-logs:${c.container}`, path: '/var/lib/docker/containers', bytes: c.bytes,
      budgetBytes: CONTAINER_LOG_BUDGET_BYTES, over: c.bytes > CONTAINER_LOG_BUDGET_BYTES,
    });
  }
  return lines;
}

/** One line per item, for the terminal: `jetstream  1.2 GiB / 5.0 GiB  ok`. */
export function formatBudget(lines: readonly BudgetLine[], usedPct: number): string {
  const size = (b: number | null): string => (b === null ? '—' : b >= GiB ? `${(b / GiB).toFixed(1)} GiB` : `${(b / MiB).toFixed(1)} MiB`);
  const rows = lines.map((l) => `${l.id.padEnd(40)} ${size(l.bytes).padStart(10)} / ${size(l.budgetBytes).padStart(10)}  ${l.over ? 'OVER' : 'ok'}`);
  const tone = usedPct >= DISK_P1_PCT ? 'P1' : usedPct >= DISK_P2_PCT ? 'P2' : 'ok';
  return [...rows, `disk ${usedPct.toFixed(1)} % used (${tone})`].join('\n');
}
```

- [ ] **Step 4: Run them and see them pass**

Run: `pnpm --filter @jeeta/ops exec jest --config jest.config.cjs src/domain/backup-rules.spec.ts src/domain/host-job.spec.ts src/domain/disk-budget.spec.ts && pnpm typecheck && pnpm lint`
Expected: `Tests: 9 passed, 9 total` (backup-rules 4, host-job 3, disk-budget 2); type-check and lint silent.

- [ ] **Step 5: Commit**

```bash
cd ..
git add v2/deploy/ops/src/domain/backup-rules.ts v2/deploy/ops/src/domain/backup-rules.spec.ts v2/deploy/ops/src/domain/host-job.ts v2/deploy/ops/src/domain/host-job.spec.ts v2/deploy/ops/src/domain/disk-budget.ts v2/deploy/ops/src/domain/disk-budget.spec.ts
git commit -m "feat(v2-ops): backup naming, retention, the 95 % refusal, host-job status files and the disk budget"
cd v2
```

---

### Task 5: The update decisions — migrations applied, steps to revert, green

Spec §12.5 ("az önceki migrasyonların `down.sql`'ini çalıştırır ve önceki imaja döner"; green = every restarted service's heartbeat `up` and none of its K1 checks `down`, `unknown` does not block, at most 180 s), §11.2 (the down runner of `@jeeta/persistence-pg` reverts the newest migrations: `--steps N`); contracts §6.6(g) "Green for update.sh" (`services[s].green === true` and `services[s].instance` differs from the one before the restart), D225, `MonitorSnapshotSchema`. The monitor itself restarts during an update: its row is trusted only after its `bootId` changed.

**Files:**
- Create: `v2/deploy/ops/src/domain/update-rules.ts`
- Test: `v2/deploy/ops/src/domain/update-rules.spec.ts`

**Interfaces:**
- Consumes: plan 01a — `MonitorSnapshot`, `ServiceName` (`@jeeta/contracts`); Task 1 fixtures `snapshot`, `BOOT_A`, `BOOT_B`.
- Produces: `GREEN_WAIT_MS = 180_000`, `GREEN_POLL_MS = 2_000`, `newlyApplied(before, after): { ok: true; names: string[] } | { ok: false; reason: string }`, `downSteps(appliedNow, ours): { ok: true; steps: number } | { ok: false; reason: string }`, `interface GreenTarget { service: ServiceName; instanceBefore: string | null }`, `type GreenWait = { service; reason: 'NOT_REPORTED' | 'SAME_INSTANCE' | 'NOT_GREEN' }`, `evaluateGreen(snap, targets, monitorBootBefore): GreenWait[]`, `instancesOf(snap | null): { boot: string | null; instances: Partial<Record<ServiceName, string>> }`.

- [ ] **Step 1: Write the failing test**

`v2/deploy/ops/src/domain/update-rules.spec.ts`:

```ts
import { downSteps, evaluateGreen, instancesOf, newlyApplied } from './update-rules';
import { BOOT_A, BOOT_B, snapshot } from '../../test/unit/fixtures';

const A = '20261002000000_baseline';
const B = '20261010120000_add_column';
const C = '20261011090000_add_index';

describe('migrations applied by one update (spec §11.2, §12.5)', () => {
  it('is the set difference, oldest first', () => {
    expect(newlyApplied([A], [A, C, B])).toEqual({ ok: true, names: [B, C] });
    expect(newlyApplied([A, B], [A, B])).toEqual({ ok: true, names: [] });
  });
  it('refuses a history that lost a migration or holds a foreign name', () => {
    expect(newlyApplied([A, B], [A])).toMatchObject({ ok: false });
    expect(newlyApplied([A], [A, 'manual fix'])).toMatchObject({ ok: false });
  });
  it('reverts --steps N only when the N newest applied are exactly this update’s', () => {
    expect(downSteps([A, B, C], [B, C])).toEqual({ ok: true, steps: 2 });
    expect(downSteps([A, B, C], [])).toEqual({ ok: true, steps: 0 });
    expect(downSteps([A, B, C], [B])).toMatchObject({ ok: false });
  });
});

describe('green for update.sh (contracts §6.6(g), D225)', () => {
  const before = instancesOf(snapshot({ instanceSuffix: '1' }));
  const targets = (['auth', 'mail', 'monitor'] as const).map((service) => ({ service, instanceBefore: before.instances[service] ?? null }));
  it('waits while a restarted service still shows its old instance', () => {
    expect(evaluateGreen(snapshot({ instanceSuffix: '1', boot: BOOT_A }), targets, before.boot)).toEqual([
      { service: 'auth', reason: 'SAME_INSTANCE' }, { service: 'mail', reason: 'SAME_INSTANCE' }, { service: 'monitor', reason: 'SAME_INSTANCE' },
    ]);
  });
  it('waits for green on the new instance, then passes', () => {
    expect(evaluateGreen(snapshot({ instanceSuffix: '2', boot: BOOT_B, notGreen: ['mail'] }), targets, before.boot)).toEqual([{ service: 'mail', reason: 'NOT_GREEN' }]);
    expect(evaluateGreen(snapshot({ instanceSuffix: '2', boot: BOOT_B }), targets, before.boot)).toEqual([]);
  });
  it('treats a service the monitor has not heard from as not yet green', () => {
    expect(evaluateGreen(snapshot({ instanceSuffix: '2', boot: BOOT_B, missing: ['auth'] }), targets, before.boot)).toEqual([{ service: 'auth', reason: 'NOT_REPORTED' }]);
  });
  it('on a first install any instance counts', () => {
    const first = (['auth'] as const).map((service) => ({ service, instanceBefore: null }));
    expect(evaluateGreen(snapshot({}), first, null)).toEqual([]);
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run: `pnpm --filter @jeeta/ops exec jest --config jest.config.cjs src/domain/update-rules.spec.ts`
Expected: FAIL — `Cannot find module './update-rules' from 'src/domain/update-rules.spec.ts'`.

- [ ] **Step 3: Implement**

`v2/deploy/ops/src/domain/update-rules.ts`:

```ts
// v2/deploy/ops/src/domain/update-rules.ts — the decisions of update.sh (spec §12.5, §11.2 "Genişlet / daralt"; contracts
// §3.4 CLIs, §6.6(g) "Green for update.sh", D225). Pure.
import type { MonitorSnapshot, ServiceName } from '@jeeta/contracts';

/** Spec §12.5: after the restarts, wait at most this long for the monitor's snapshot to turn green. */
export const GREEN_WAIT_MS = 180_000 as const;
/** How often update.sh reads GET /snapshot while it waits (decided; the snapshot changes every second). */
export const GREEN_POLL_MS = 2_000 as const;

const MIGRATION_DIR_RE = /^\d{14}_[a-z0-9_]+$/;

/** The migrations this update applied to one database: the names present after and absent before. A name that
 *  disappeared, or a name that is not `<YYYYMMDDHHMMSS>_<name>`, means someone changed the history by hand. */
export function newlyApplied(before: readonly string[], after: readonly string[]): { ok: true; names: string[] } | { ok: false; reason: string } {
  for (const n of [...before, ...after]) if (!MIGRATION_DIR_RE.test(n)) return { ok: false, reason: `unexpected migration name ${n}` };
  const lost = before.filter((n) => !after.includes(n));
  if (lost.length > 0) return { ok: false, reason: `migrations disappeared: ${lost.join(', ')}` };
  return { ok: true, names: after.filter((n) => !before.includes(n)).sort() };
}

/** Rollback of one database (spec §12.5 "az önceki migrasyonların down.sql'ini çalıştırır"): `--steps N` reverts the N
 *  newest applied migrations, so it is only correct when those N are exactly the ones this update applied. */
export function downSteps(appliedNow: readonly string[], ours: readonly string[]): { ok: true; steps: number } | { ok: false; reason: string } {
  if (ours.length === 0) return { ok: true, steps: 0 };
  const newest = [...appliedNow].sort().slice(-ours.length);
  const mine = [...ours].sort();
  if (newest.join(',') !== mine.join(',')) {
    return { ok: false, reason: `the ${ours.length} newest applied migrations (${newest.join(', ')}) are not this update's (${mine.join(', ')})` };
  }
  return { ok: true, steps: ours.length };
}

export interface GreenTarget {
  service: ServiceName;
  /** The instance before the restart; null on a first install (any instance counts). */
  instanceBefore: string | null;
}
export type GreenWait = { service: ServiceName; reason: 'NOT_REPORTED' | 'SAME_INSTANCE' | 'NOT_GREEN' };

/** Contracts §6.6(g): every restarted service is `green` (heartbeat up, none of its K1 checks down; `unknown` does not
 *  block) with an instance other than the one before the restart. The monitor's own row: a new `bootId`. */
export function evaluateGreen(snap: MonitorSnapshot, targets: readonly GreenTarget[], monitorBootBefore: string | null): GreenWait[] {
  const waits: GreenWait[] = [];
  for (const t of targets) {
    const row = snap.services.find((s) => s.service === t.service);
    if (row === undefined || row.instance === null) {
      waits.push({ service: t.service, reason: 'NOT_REPORTED' });
      continue;
    }
    const restarted = t.service === 'monitor'
      ? monitorBootBefore === null || snap.bootId !== monitorBootBefore
      : t.instanceBefore === null || row.instance !== t.instanceBefore;
    if (!restarted) waits.push({ service: t.service, reason: 'SAME_INSTANCE' });
    else if (!row.green) waits.push({ service: t.service, reason: 'NOT_GREEN' });
  }
  return waits;
}

/** The instances to compare against, read from the snapshot taken before the restarts. */
export function instancesOf(snap: MonitorSnapshot | null): { boot: string | null; instances: Partial<Record<ServiceName, string>> } {
  if (snap === null) return { boot: null, instances: {} };
  const instances: Partial<Record<ServiceName, string>> = {};
  for (const s of snap.services) if (s.instance !== null) instances[s.service] = s.instance;
  return { boot: snap.bootId, instances };
}
```

- [ ] **Step 4: Run it and see it pass**

Run: `pnpm --filter @jeeta/ops exec jest --config jest.config.cjs src/domain/update-rules.spec.ts && pnpm typecheck && pnpm lint`
Expected: `Tests: 7 passed, 7 total`; type-check and lint silent.

- [ ] **Step 5: Commit**

```bash
cd ..
git add v2/deploy/ops/src/domain/update-rules.ts v2/deploy/ops/src/domain/update-rules.spec.ts
git commit -m "feat(v2-ops): decide which migrations an update applied and when the restarted services are green"
cd v2
```

---

### Task 6: The security review of the internet-facing path — checklist and machine audit evaluators

Spec §10.1 (two independent gates: Cloudflare Access and the gateway's own Access check), §10.5 (LUKS with TPM, adb on localhost, containers without the host loopback), §12.4 (no inbound port; SSH over Tailscale), §12.5 (no self-hosted runner), §9.7 (bounded logs), T17; contracts D125 (`/health/*` and `/metrics` exempt from Access), D126 (the Access check fails closed). The review has two halves: a written checklist that names, for every control on the path, where it is enforced and which test or audit line proves it; and pure evaluators (A1–A13) that turn the text a host command prints into `pass`/`fail` with a reason, so `jeeta-ops audit` (Task 12) can re-run the machine half after every release. The repository is public: the checklist states requirements and evidence, never an attack recipe.

**Files:**
- Create: `v2/deploy/ops/src/domain/audit.ts`, `v2/docs/security/internet-facing-path.md`
- Test: `v2/deploy/ops/src/domain/audit.spec.ts`

**Interfaces:**
- Consumes: nothing beyond the language.
- Produces: `type AuditState = 'pass' | 'fail' | 'unknown'`, `interface AuditFinding { id; title; state; detail }`, `auditListeners(ssOutput)` (A1), `auditFirewall(ufwVerbose)` (A2), `auditSshd(sshdT)` (A3), `auditDockerDaemon(daemonJson | null)` (A4), `interface ContainerFacts { service; privileged; networkMode; pidMode; readonlyRootfs; user; mountSources; portHostIps }`, `auditContainers(facts)` (A5), `auditGatewayEdge(status | null, headers)` (A6), `auditMetricsText(service, text)` (A7), `auditDiskEncryption(lsblkJson)` (A8), `auditUnattendedUpgrades(conf | null)` (A9), `HELD_PACKAGES`, `auditHeldPackages(showhold)` (A10), `auditNoRunner(units)` (A11), `auditTimeSync(timedatectl)` (A12), `auditJournald(dropIn | null)` (A13), `auditPassed(findings)`.

- [ ] **Step 1: Write the failing test**

`v2/deploy/ops/src/domain/audit.spec.ts` (synthetic command output only: documentation and Tailscale-range addresses):

```ts
import {
  auditContainers, auditDiskEncryption, auditDockerDaemon, auditFirewall, auditGatewayEdge, auditHeldPackages, auditJournald,
  auditListeners, auditMetricsText, auditNoRunner, auditPassed, auditSshd, auditTimeSync, auditUnattendedUpgrades, type ContainerFacts,
} from './audit';

// Synthetic command output (spec §10.6): documentation addresses only.
const SS_OK = [
  'LISTEN 0      4096   127.0.0.53%lo:53    0.0.0.0:*',
  'LISTEN 0      4096       127.0.0.1:4100  0.0.0.0:*',
  'LISTEN 0      4096       127.0.0.1:5440  0.0.0.0:*',
  'LISTEN 0      4096         0.0.0.0:22    0.0.0.0:*',
  'LISTEN 0      4096       100.101.102.103:41641 0.0.0.0:*',
  'LISTEN 0      4096           [::1]:5037     [::]:*',
  'LISTEN 0      4096            [::]:22       [::]:*',
].join('\n');
const UFW_OK = [
  'Status: active', 'Logging: on (low)', 'Default: deny (incoming), allow (outgoing), deny (routed)', 'New profiles: skip', '',
  'To                         Action      From', '--                         ------      ----',
  '22/tcp on tailscale0       ALLOW IN    Anywhere', '22/tcp (v6) on tailscale0  ALLOW IN    Anywhere (v6)', '',
].join('\n');
const container = (over: Partial<ContainerFacts> = {}): ContainerFacts => ({
  service: 'gateway', privileged: false, networkMode: 'jeeta-v2', pidMode: '', readonlyRootfs: true, user: '10100:10100',
  mountSources: ['/var/lib/docker/volumes/jeeta-v2_gateway-jwks/_data'], portHostIps: ['127.0.0.1'], ...over,
});

describe('machine audit (v2/docs/security/internet-facing-path.md)', () => {
  it('A1 passes loopback, Tailscale and SSH, fails any other open address', () => {
    expect(auditListeners(SS_OK).state).toBe('pass');
    const bad = auditListeners(`${SS_OK}\nLISTEN 0 4096 0.0.0.0:5440 0.0.0.0:*\nLISTEN 0 4096 192.0.2.10:4222 0.0.0.0:*`);
    expect(bad.state).toBe('fail');
    expect(bad.detail).toBe('0.0.0.0:5440 listens beyond loopback; 192.0.2.10:4222 listens beyond loopback');
  });
  it('A2 wants ufw active, deny incoming, SSH on tailscale0 only', () => {
    expect(auditFirewall(UFW_OK).state).toBe('pass');
    expect(auditFirewall(UFW_OK.replace('Status: active', 'Status: inactive')).detail).toContain('ufw is not active');
    expect(auditFirewall(`${UFW_OK}4100/tcp                   ALLOW IN    Anywhere\n`).detail).toContain('extra rule: 4100/tcp');
  });
  it('A3 wants key-only SSH without root', () => {
    const ok = 'pubkeyauthentication yes\npasswordauthentication no\nkbdinteractiveauthentication no\npermitrootlogin no';
    expect(auditSshd(ok).state).toBe('pass');
    expect(auditSshd(ok.replace('passwordauthentication no', 'passwordauthentication yes')).detail).toBe('passwordauthentication is yes (want no)');
  });
  it('A4 wants bounded logs and no TCP daemon socket', () => {
    expect(auditDockerDaemon('{"log-driver":"json-file","log-opts":{"max-size":"20m","max-file":"5"},"live-restore":true}').state).toBe('pass');
    expect(auditDockerDaemon('{"log-driver":"json-file","log-opts":{"max-size":"20m","max-file":"5"},"hosts":["tcp://0.0.0.0:2375"]}').detail).toContain('TCP');
    expect(auditDockerDaemon(null).state).toBe('fail');
  });
  it('A5 fails the socket mount, host networking, a wide port and a writable root app', () => {
    expect(auditContainers([container()]).state).toBe('pass');
    const bad = auditContainers([container({ mountSources: ['/var/run/docker.sock'] }), container({ service: 'mail', networkMode: 'host' }),
      container({ service: 'auth', portHostIps: ['0.0.0.0'] }), container({ service: 'agent', readonlyRootfs: false })]);
    expect(bad.detail).toBe('gateway: mounts /var/run/docker.sock; mail: host network or pid namespace; auth: port published on "0.0.0.0"; agent: writable root file system');
    expect(auditContainers([]).state).toBe('fail');
  });
  it('A6 wants 403 and the security headers without an Access assertion', () => {
    const headers = { 'content-security-policy': "default-src 'self'; script-src 'self'; object-src 'none'; frame-ancestors 'none'; base-uri 'none'", 'x-content-type-options': 'nosniff' };
    expect(auditGatewayEdge(403, headers).state).toBe('pass');
    expect(auditGatewayEdge(200, headers).detail).toContain('answered 200');
    expect(auditGatewayEdge(403, {}).detail).toContain('Content-Security-Policy');
    expect(auditGatewayEdge(null, {}).state).toBe('fail');
  });
  it('A7 finds an address or a phone number in metrics', () => {
    expect(auditMetricsText('mail', 'jeeta_mail_sends_total{service="mail"} 3').state).toBe('pass');
    expect(auditMetricsText('mail', 'x{to="someone@example.com"} 1').state).toBe('fail');
    expect(auditMetricsText('phone', 'x{peer="+905000000001"} 1').state).toBe('fail');
  });
  it('A8–A13 read their files', () => {
    expect(auditDiskEncryption('{"blockdevices":[{"name":"vg-root","type":"lvm","children":[{"name":"dm_crypt-0","type":"crypt","children":[{"name":"nvme0n1p3","type":"part"}]}]}]}').state).toBe('pass');
    expect(auditDiskEncryption('{"blockdevices":[{"name":"nvme0n1p2","type":"part"}]}').state).toBe('fail');
    expect(auditUnattendedUpgrades('APT::Periodic::Update-Package-Lists "1";\nAPT::Periodic::Unattended-Upgrade "1";\n').state).toBe('pass');
    expect(auditUnattendedUpgrades(null).state).toBe('fail');
    expect(auditHeldPackages('docker-ce\ndocker-ce-cli\ncontainerd.io\ndocker-compose-plugin\n').detail).toBe('docker-buildx-plugin is not held');
    expect(auditNoRunner('actions.runner.acme-kds.box.service loaded active running GitHub Actions Runner').state).toBe('fail');
    expect(auditNoRunner('ssh.service loaded active running OpenBSD Secure Shell server').state).toBe('pass');
    expect(auditTimeSync('NTPSynchronized=yes').state).toBe('pass');
    expect(auditJournald('[Journal]\nSystemMaxUse=1G\n').state).toBe('pass');
    expect(auditPassed([auditTimeSync('NTPSynchronized=no')])).toBe(false);
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run: `pnpm --filter @jeeta/ops exec jest --config jest.config.cjs src/domain/audit.spec.ts`
Expected: FAIL — `Cannot find module './audit' from 'src/domain/audit.spec.ts'`.

- [ ] **Step 3: Implement the evaluators and write the checklist**

`v2/deploy/ops/src/domain/audit.ts`:

```ts
// v2/deploy/ops/src/domain/audit.ts — the machine half of the internet-facing security review (spec §10.1, §10.5,
// §12.1, §12.4, T17; v2/docs/security/internet-facing-path.md). Each evaluator reads the text a host command printed
// and says pass or fail with a reason. Pure.
export type AuditState = 'pass' | 'fail' | 'unknown';
export interface AuditFinding { id: string; title: string; state: AuditState; detail: string }

const finding = (id: string, title: string, problems: string[], unknownWhen = false): AuditFinding => ({
  id, title, state: unknownWhen ? 'unknown' : problems.length === 0 ? 'pass' : 'fail', detail: problems.join('; ') || 'ok',
});

/** Addresses a listener may bind: loopback, systemd-resolved's stub, and the Tailscale interface's ranges. */
function hostAllowed(host: string): boolean {
  const h = host.replace(/^\[|\]$/g, '').replace(/%.*$/, '');
  if (h === '127.0.0.1' || h === '::1' || h === '127.0.0.53' || h === '127.0.0.54') return true;
  const v4 = /^100\.(\d+)\.\d+\.\d+$/.exec(h);
  if (v4?.[1] !== undefined && Number(v4[1]) >= 64 && Number(v4[1]) <= 127) return true; // 100.64.0.0/10 (Tailscale)
  return /^fd7a:115c:a1e0:/i.test(h);                                                      // Tailscale ULA
}

/** A1 (spec §12.4 "Makineye dışarıdan gelen port açılmaz"): `ss -H -ltn`. Only SSH may listen on every address; ufw
 *  limits it to tailscale0 (A2). */
export function auditListeners(ssOutput: string): AuditFinding {
  const problems: string[] = [];
  for (const line of ssOutput.split('\n').map((l) => l.trim()).filter(Boolean)) {
    const local = line.split(/\s+/)[3];
    if (local === undefined) { problems.push(`unparsable line: ${line}`); continue; }
    const at = local.lastIndexOf(':');
    const host = local.slice(0, at);
    const port = local.slice(at + 1);
    if (hostAllowed(host)) continue;
    if (port === '22') continue;
    problems.push(`${host}:${port} listens beyond loopback`);
  }
  return finding('A1', 'no TCP listener beyond loopback except SSH', problems);
}

/** A2: `ufw status verbose` — active, deny incoming, and the only ALLOW IN is SSH on tailscale0. */
export function auditFirewall(ufwVerbose: string): AuditFinding {
  const problems: string[] = [];
  if (!/^Status: active$/m.test(ufwVerbose)) problems.push('ufw is not active');
  if (!/^Default: deny \(incoming\)/m.test(ufwVerbose)) problems.push('incoming traffic is not denied by default');
  for (const line of ufwVerbose.split('\n')) {
    if (!/\bALLOW IN\b/.test(line)) continue;
    if (!/^22\/tcp( \(v6\))? on tailscale0\s+ALLOW IN\s+Anywhere( \(v6\))?\s*$/.test(line.trim())) problems.push(`extra rule: ${line.trim()}`);
  }
  return finding('A2', 'firewall: deny incoming, SSH only on tailscale0', problems);
}

/** A3: `sshd -T` — keys only, no root login. */
export function auditSshd(sshdT: string): AuditFinding {
  const want: Record<string, string> = {
    passwordauthentication: 'no', kbdinteractiveauthentication: 'no', permitrootlogin: 'no', pubkeyauthentication: 'yes',
  };
  const got = new Map(sshdT.split('\n').map((l) => l.trim().split(/\s+/)).filter((p) => p.length >= 2).map((p) => [p[0] ?? '', p[1] ?? '']));
  const problems = Object.entries(want).filter(([k, v]) => got.get(k) !== v).map(([k, v]) => `${k} is ${got.get(k) ?? 'unset'} (want ${v})`);
  return finding('A3', 'SSH: keys only, no root login', problems);
}

/** A4: `/etc/docker/daemon.json` — bounded json-file logs (spec §9.7), no TCP socket. */
export function auditDockerDaemon(daemonJson: string | null): AuditFinding {
  if (daemonJson === null) return finding('A4', 'Docker daemon: log limits, no TCP socket', ['/etc/docker/daemon.json is missing']);
  const problems: string[] = [];
  let d: { 'log-driver'?: unknown; 'log-opts'?: { 'max-size'?: unknown; 'max-file'?: unknown }; hosts?: unknown };
  try {
    d = JSON.parse(daemonJson) as typeof d;
  } catch {
    return finding('A4', 'Docker daemon: log limits, no TCP socket', ['daemon.json is not JSON']);
  }
  if (d['log-driver'] !== 'json-file') problems.push('log-driver is not json-file');
  if (d['log-opts']?.['max-size'] !== '20m' || d['log-opts']['max-file'] !== '5') problems.push('log-opts are not max-size 20m, max-file 5');
  if (Array.isArray(d.hosts) && d.hosts.some((h) => typeof h === 'string' && h.startsWith('tcp:'))) problems.push('the daemon listens on TCP');
  return finding('A4', 'Docker daemon: log limits, no TCP socket', problems);
}

/** The parts of `docker inspect` the container audit reads. */
export interface ContainerFacts {
  service: string;
  privileged: boolean;
  networkMode: string;
  pidMode: string;
  readonlyRootfs: boolean;
  user: string;
  mountSources: string[];
  portHostIps: string[];
}
const APP = new Set(['gateway', 'auth', 'mail', 'conversation', 'agent', 'monitor']);
/** A5 (spec §12.1 "Hiçbir konteyner Docker soketine, kanıt dizinine ya da ana makinenin döngü adresine erişmez"). */
export function auditContainers(containers: readonly ContainerFacts[]): AuditFinding {
  const problems: string[] = [];
  if (containers.length === 0) problems.push('no jeeta-v2 container is running');
  for (const c of containers) {
    if (c.privileged) problems.push(`${c.service}: privileged`);
    if (c.networkMode === 'host' || c.pidMode === 'host') problems.push(`${c.service}: host network or pid namespace`);
    for (const s of c.mountSources) if (/docker\.sock$|^\/var\/lib\/jeeta-phone(\/|$)|^\/$/.test(s)) problems.push(`${c.service}: mounts ${s}`);
    for (const ip of c.portHostIps) if (ip !== '127.0.0.1') problems.push(`${c.service}: port published on "${ip || '0.0.0.0'}"`);
    if (APP.has(c.service)) {
      if (!c.readonlyRootfs) problems.push(`${c.service}: writable root file system`);
      if (c.user === '' || /^(0|root)(:|$)/.test(c.user)) problems.push(`${c.service}: runs as root`);
    }
  }
  return finding('A5', 'containers: no socket, no host namespaces, loopback ports only, read-only', problems);
}

/** A6: the gateway's own Access check (spec §7.7, D126) — on loopback, without `Cf-Access-Jwt-Assertion`, the API
 *  refuses, and every answer carries the security headers. */
export function auditGatewayEdge(status: number | null, headers: Readonly<Record<string, string>>): AuditFinding {
  if (status === null) return finding('A6', 'gateway refuses a request without the Access assertion', ['gateway did not answer on 127.0.0.1:4100'], false);
  const problems: string[] = [];
  if (status !== 403) problems.push(`GET /api/auth/me without an Access assertion answered ${status} (want 403)`);
  const csp = headers['content-security-policy'] ?? '';
  if (!csp.includes("default-src 'self'") || !csp.includes("frame-ancestors 'none'")) problems.push('Content-Security-Policy missing or weakened');
  if ((headers['x-content-type-options'] ?? '') !== 'nosniff') problems.push('X-Content-Type-Options is not nosniff');
  return finding('A6', 'gateway refuses a request without the Access assertion', problems);
}

/** A7 (D125: `/metrics` is exempt from the Access check): the metrics text carries no address or phone number. */
export function auditMetricsText(service: string, text: string): AuditFinding {
  const problems: string[] = [];
  if (/[A-Za-z0-9._%+-]+@[A-Za-z0-9-]+(\.[A-Za-z0-9-]+)+/.test(text)) problems.push(`${service} /metrics contains an e-mail address`);
  if (/\+\d{8,15}\b/.test(text)) problems.push(`${service} /metrics contains a phone number`);
  return finding('A7', `${service} /metrics holds no personal data`, problems);
}

/** A8: the root file system sits on LUKS (spec §10.5) — `lsblk -J -s -o NAME,TYPE <root source>` lists its ancestors. */
export function auditDiskEncryption(lsblkJson: string): AuditFinding {
  interface Node { type?: string; children?: Node[] }
  let doc: { blockdevices?: Node[] };
  try {
    doc = JSON.parse(lsblkJson) as typeof doc;
  } catch {
    return finding('A8', 'root file system on LUKS', ['lsblk output is not JSON']);
  }
  const hasCrypt = (n: Node): boolean => n.type === 'crypt' || (n.children ?? []).some(hasCrypt);
  return finding('A8', 'root file system on LUKS', (doc.blockdevices ?? []).some(hasCrypt) ? [] : ['no crypt device under the root file system']);
}

/** A9: automatic security updates (`/etc/apt/apt.conf.d/20auto-upgrades`). */
export function auditUnattendedUpgrades(conf: string | null): AuditFinding {
  const ok = conf !== null && /APT::Periodic::Unattended-Upgrade\s+"1";/.test(conf) && /APT::Periodic::Update-Package-Lists\s+"1";/.test(conf);
  return finding('A9', 'unattended security upgrades on', ok ? [] : ['20auto-upgrades does not enable unattended upgrades']);
}

export const HELD_PACKAGES = ['containerd.io', 'docker-buildx-plugin', 'docker-ce', 'docker-ce-cli', 'docker-compose-plugin'] as const;
/** A10: Docker is held at its pinned version (`apt-mark showhold`), so an unattended upgrade never restarts the stack. */
export function auditHeldPackages(showhold: string): AuditFinding {
  const held = new Set(showhold.split('\n').map((l) => l.trim()).filter(Boolean));
  return finding('A10', 'Docker packages held', HELD_PACKAGES.filter((p) => !held.has(p)).map((p) => `${p} is not held`));
}

/** A11 (spec §12.5 "Makinede kendi barındırdığımız bir CI koşucusu kurulmaz"): `systemctl list-units --all --plain --no-legend`. */
export function auditNoRunner(units: string): AuditFinding {
  const bad = units.split('\n').filter((l) => /actions\.runner|github-runner|gitlab-runner/i.test(l)).map((l) => l.trim().split(/\s+/)[0] ?? l);
  return finding('A11', 'no self-hosted CI runner', bad.map((u) => `unit ${u}`));
}

/** A12: the clock is synchronised (`timedatectl show -p NTPSynchronized`); the monitor's clock checks rely on it. */
export function auditTimeSync(timedatectl: string): AuditFinding {
  return finding('A12', 'time synchronised', /^NTPSynchronized=yes$/m.test(timedatectl) ? [] : ['NTPSynchronized is not yes']);
}

/** A13: journald is bounded (spec §9.7 disk budget; R8 `/etc/systemd/journald.conf.d/50-jeeta.conf`). */
export function auditJournald(dropIn: string | null): AuditFinding {
  const ok = dropIn !== null && /^SystemMaxUse=1G$/m.test(dropIn);
  return finding('A13', 'journald capped at 1 GiB', ok ? [] : ['50-jeeta.conf missing or not SystemMaxUse=1G']);
}

export const auditPassed = (findings: readonly AuditFinding[]): boolean => findings.every((f) => f.state === 'pass');
```

`v2/docs/security/internet-facing-path.md`:

````markdown
# Security review: the internet-facing path of Jeeta v2

Spec §10.1, §10.5, §12.4, §12.5, T17; contracts D125, D126, §5.7. Owner: the operator. Run the machine half with
`sudo jeeta-ops audit` after every release and every change to the machine; read this whole page once a quarter and
write the date and the result into the deployment log. This page states requirements and where they are proven; it
never describes how to attack anything.

## 1. The path

```
browser ──TLS──▶ Cloudflare edge ──Access login (the operator's address only)──▶ Cloudflare Tunnel
        ──outbound connection opened by cloudflared on the machine──▶ gateway:4100 (compose network)
        ──Access assertion checked again, cookie session, CSRF triple, step-up──▶ NATS (gateway's nkey user)
        ──▶ the services
```

Nothing else on the machine is reachable from outside: compose publishes every port on `127.0.0.1` only, the phone
stack binds `127.0.0.1`, and SSH is reachable only over Tailscale.

## 2. Controls and their evidence

| # | Control | Enforced by | Evidence |
|---|---|---|---|
| C1 | No inbound port on the machine; only SSH listens beyond loopback, and the firewall admits it only on `tailscale0` | ufw, compose `127.0.0.1:` ports, Tailscale | `jeeta-ops audit` A1, A2; `checkComposeConfig` refuses a port on another address before every update (`compose.spec.ts` "a port on every address") |
| C2 | Cloudflare Access in front of the console, policy = the operator's address only | Cloudflare Zero Trust | owner checks 1, 2 and 5 of `docs/runbooks/console-access.md` §4 |
| C3 | The gateway re-checks the Access assertion and fails closed (`GATEWAY_ACCESS_DENIED`, D126); `GATEWAY_CF_ACCESS_REQUIRED=false` is refused in production | gateway | plan 04: `services/gateway/src/adapters/outbound/access/cloudflare-access.adapter.spec.ts`, `src/adapters/inbound/http/http-edge.spec.ts`; audit A6 (403 on loopback without an assertion) |
| C4 | Session cookies `httpOnly; Secure; SameSite=Strict`, `__Host-` access cookie, `__Secure-` refresh cookie on `/api/auth` | gateway | plan 04: `services/gateway/src/domain/cookies.spec.ts`; owner check 2 of `console-access.md` §4 |
| C5 | State-changing requests need the custom header, `Origin` = the console origin and `Sec-Fetch-Site: same-origin` | gateway | plan 04: `services/gateway/src/domain/csrf.spec.ts` |
| C6 | Credential-changing commands need a TOTP step-up younger than 300 s, re-checked by the responder | gateway, every responder | plan 04: `services/gateway/src/application/request-pipeline.spec.ts`; plan 01b's command handler tests |
| C7 | Security headers: CSP `default-src 'self'; script-src 'self'; object-src 'none'; frame-ancestors 'none'; base-uri 'none'`, `X-Content-Type-Options: nosniff` | gateway | plan 04: `services/gateway/src/domain/edge-policy.spec.ts`; audit A6 |
| C8 | The gateway holds no database and no secret besides its nkey seed; no container mounts the Docker socket, the evidence directory or the host root | compose | `checkComposeConfig` (`compose.spec.ts` "the Docker socket", "the evidence directory"); audit A5 |
| C9 | The operator's token never travels on the bus; only the gateway may publish operator commands | NATS permissions generated from the publisher table | plan 01b: `tests/libs-contract/test/nats-permissions.contract.spec.ts` |
| C10 | `/health/*` and `/metrics` are exempt from Access (D125) but reachable only on loopback and the compose network, and carry no personal data | compose ports, the services' metrics | audit A1, A7 |
| C11 | Customer content is drawn as text only; links from data go through `SafeLink` | console | plan 01c architecture rule 11 detector |
| C12 | SSH: keys only, no root login | sshd | audit A3 |
| C13 | The disk is LUKS-encrypted and unlocked by the TPM | the installer, clevis | audit A8; owner's reboot check (`docs/runbooks/machine-setup.md` §3) |
| C14 | Security updates install themselves; Docker is held at its pinned version so an upgrade never restarts the stack unattended | apt | audit A9, A10 |
| C15 | No self-hosted CI runner on the machine (pull-request code must never reach the phone or the mailboxes) | the machine set-up | audit A11; GitHub settings check below |
| C16 | Only releases signed by `.github/workflows/v2-ci.yml` for exactly the installed `jeeta2-*` tag run | `update.sh` | `update.use-case.spec.ts`, `ops-chain.ops.spec.ts` (Review Focus 1) |
| C17 | Every secret is a 0400 file of its reader; none is an environment value | `jeeta-ops secrets` | audit A14; `checkComposeConfig` "a secret in environment" |
| C18 | The clock is synchronised (TOTP steps, token lifetimes, step-up age) | systemd-timesyncd | audit A12 |
| C19 | Logs cannot fill the disk | Docker daemon, journald | audit A4, A13 |

## 3. Accepted risks (spec §6.3, §10.3, §10.5, T17)

- **The gateway is the operator.** Whoever controls the gateway acts as the operator. That is why it holds no
  database and no secret beyond its nkey seed, and why its image is accepted only when signed.
- **Cloudflare terminates TLS.** Console traffic is visible to Cloudflare. No customer data goes to the alert channels;
  the console itself is accepted on this path (T17).
- **Physical access.** Whoever holds the phone or the machine reaches the business accounts (spec §10.5): both stay
  in a locked place.
- **One operator account.** There is no second human account to recover with; recovery is the machine-side procedure
  of `docs/runbooks/operator-2fa-recovery.md`.

## 4. Review procedure

1. `sudo jeeta-ops audit` → every line `PASS`, exit 0. A `FAIL` line names the control; fix it before anything else.
2. Owner checks 1, 2, 3 and 5 of `docs/runbooks/console-access.md` §4.
3. Tailscale admin console: only the operator's devices are in the tailnet; key expiry is on.
4. Cloudflare Zero Trust: the Access application's only policy allows the operator's address; there is no bypass rule.
5. GitHub repository settings: the tag rule protects `jeeta2-*`; Actions → Runners lists no self-hosted runner; the
   default workflow permissions are read-only; the `jeeta-v2-*` packages are public and read-only for everyone else.
6. Write the date and the result into the deployment log.
````

- [ ] **Step 4: Run it and see it pass**

Run: `pnpm --filter @jeeta/ops exec jest --config jest.config.cjs src/domain/audit.spec.ts && pnpm typecheck && pnpm lint`
Expected: `Tests: 8 passed, 8 total`; type-check and lint silent.

- [ ] **Step 5: Commit**

```bash
cd ..
git add v2/deploy/ops/src/domain/audit.ts v2/deploy/ops/src/domain/audit.spec.ts v2/docs/security/internet-facing-path.md
git commit -m "feat(v2-ops): security review of the internet-facing path and the machine audit evaluators"
cd v2
```

---

### Task 7: The ports, the in-memory machine and fetching a verified release

Spec §12.5 ("açık bir sürüm etiketi alır → özetlere çözer → her imzayı ve imzalayan kimliği doğrular → çeker"); contracts §9.6 with R1–R3. Every use case reaches the machine through ports defined once in `application/ports.ts`; the tests reach them through one in-memory double, `FakeMachine`, which records each call as a short string so a test can assert the exact order of what a use case did. The first use case: `FetchReleaseUseCase` — the bundle is verified by its tag (cosign answers the digest the signature covers), unpacked, its `release.json` must name exactly this tag and this machine's registry, and every image digest it names must carry a valid signature for this tag before a single image is pulled.

**Files:**
- Create: `v2/deploy/ops/src/application/ports.ts`, `v2/deploy/ops/src/application/fetch-release.use-case.ts`, `v2/deploy/ops/test/unit/fake-machine.ts`
- Test: `v2/deploy/ops/src/application/fetch-release.use-case.spec.ts`

**Interfaces:**
- Consumes: plan 01a — `Result`, `ok`, `err`, `FakeClock` (`@jeeta/kernel`); `DbServiceName`, `HostJobName`, `HostJobStatus`, `MonitorSnapshot` (`@jeeta/contracts`); Tasks 1–6 — `ComposeServiceView`, `ReleaseManifest`, `OpsState`, `FileFacts`, `ContainerFacts`, `DiskUsage`, `BUNDLE_IMAGE`, `RELEASE_IMAGES`, `checkReleaseTag`, `digestRef`, `tagRef`.
- Produces (`ports.ts`): `interface OpsError { code: string; message: string }`, `opsError(code, message)`, `type OpsResult<T> = Result<T, OpsError>`, `interface Logger { info; warn; error }`, and the ports `ImageVerifier { verify(ref, tag): Promise<OpsResult<string>> }`, `ImageStore { pull; extract(ref, pathInImage, dest); removeUnused(prefix, keepDigests) }`, `ComposeStack { config(tag); runOnce(tag, service); runCommand(tag, service, command); up(tag, services, wait); stop(tag, services); containerId(service); reloadNats() }`, `ClusterDb { running; databases; appliedMigrations(database); failedMigrations(database); bootstrap(tag, service, password); basebackup(toFile); pgDump(database, toFile) }`, `PhoneHost { installed; currentRelease; stage(name, fromDir); migrate(name, { up: true } | { downSteps }); appliedMigrations; activate(name); stop }`, `MonitorClient { snapshot() }`, `HostJobStore { read(job); write(status) }`, `ReleaseStore { dir; exists; readManifest; writeImagesOverride; writeComposeEnv; linkEnvFiles; envTemplates; machineEnv; activate; readState; writeState; prune }`, `NatsConfigStore { render(provisionImage); current(); install(text) }`, `FileSystem { readText; writeAtomic(path, content, { mode, uid, gid }); facts; ensureDir; list; sizeOf; rename; remove; diskUsage; uidOf }`, `Random { hex(bytes); base64(bytes) }`, `type ResticRepo = 'data' | 'erasure'`, `interface ResticSnapshot { id; time }`, `Restic { init; backupFile(repo, file, { tag, stdinFilename, time }); latest(repo, tag); forget(repo, tag, policy, prune); dump(repo, snapshotId, file, toFile); check(repo, subset) }`, `SecretPackager { pack(paths, recipient, toFile); tarDir(dir, toFile) }`, `DrillSandbox { cleanup; restore(tar); start; pgHost; query(database, sql); runRestoreHold(image, databaseUrl, reason) }`, `PgDataVolume { saveAndWipe(saveTo); restore(tar) }`, `HostProbe { command; file; http; containerFacts; du; containerLogSizes }`.
- Produces (`fetch-release.use-case.ts`): `interface FetchReleaseDeps { verifier; images; releases; registry }`, `interface FetchedRelease { manifest; bundleDigest }`, `class FetchReleaseUseCase { execute(tag, { pullPhone }): Promise<OpsResult<FetchedRelease>> }`.
- Produces (`test/unit/fake-machine.ts`): `InstantSleeper`, `silentLogger`, `UNSIGNED`, `class FakeMachine` (with `calls`, `signatures`, `tagDigest`, `manifests`, `envTemplatesByTag`, `machineEnvs`, `migrations`, `pendingMigrations`, `failedRows`, `failing`, `containerIds`, `snapshots`, `state`, `jobsByName`, `natsConf`, `natsRendered`, `phoneInstalled`, `files`, `dirs`, `users`, `disk`, `sizes`, `resticSnapshots`, `queries`, `fail(call)`, `asPhone()`, `asReleases()`, `asPgData()`, `asCompose()`, `asDrill()`), `composeView(name, m)`, `opsErr(code)`.

- [ ] **Step 1: Write the ports and the in-memory machine, then the failing test**

`v2/deploy/ops/src/application/ports.ts`:

```ts
// v2/deploy/ops/src/application/ports.ts — what the ops use cases need from the machine. Implemented in
// src/adapters/ (docker, cosign, restic, postgres, the file system, HTTP); faked in test/unit/fake-machine.ts.
import type { Result } from '@jeeta/kernel';
import type { DbServiceName, HostJobName, HostJobStatus, MonitorSnapshot } from '@jeeta/contracts';
import type { ComposeServiceView } from '../domain/compose';
import type { ReleaseManifest } from '../domain/release';
import type { OpsState } from '../domain/ops-state';
import type { FileFacts } from '../domain/secrets';
import type { ContainerFacts } from '../domain/audit';
import type { DiskUsage } from '../domain/backup-rules';

/** Every failure of an ops step: a stable code (update codes or HOST_JOB_ERROR_CODES) and an English message that never
 *  holds a secret, an address or customer data. */
export interface OpsError { code: string; message: string }
export const opsError = (code: string, message: string): OpsError => ({ code, message });
export type OpsResult<T> = Result<T, OpsError>;

export interface Logger {
  info(msg: string, fields?: Record<string, unknown>): void;
  warn(msg: string, fields?: Record<string, unknown>): void;
  error(msg: string, fields?: Record<string, unknown>): void;
}

/** cosign verify (keyless in production, R3): the digest the signature covers, for exactly this release tag. */
export interface ImageVerifier {
  verify(ref: string, tag: string): Promise<OpsResult<string>>;
}

export interface ImageStore {
  pull(ref: string): Promise<OpsResult<void>>;
  /** Unpacks one directory of an image (`docker create` + `docker cp` + `docker rm`) into an empty `dest`. */
  extract(ref: string, pathInImage: string, dest: string): Promise<OpsResult<void>>;
  /** Removes local images of `repositoryPrefix` (ghcr.io/<owner>/jeeta-v2-) whose digest is not in `keepDigests`. */
  removeUnused(repositoryPrefix: string, keepDigests: readonly string[]): Promise<number>;
}

/** `docker compose -p jeeta-v2` over one release directory (deploy/compose/compose.yaml + images.yaml, R4). */
export interface ComposeStack {
  config(tag: string): Promise<OpsResult<ComposeServiceView[]>>;
  /** A one-shot step: `up --no-deps --force-recreate --exit-code-from <s> <s>`. */
  runOnce(tag: string, service: string): Promise<OpsResult<void>>;
  /** `run --rm --no-deps <service> <command…>`. */
  runCommand(tag: string, service: string, command: readonly string[]): Promise<OpsResult<void>>;
  /** `up -d --no-deps [--wait] <services…>`. */
  up(tag: string, services: readonly string[], wait: boolean): Promise<OpsResult<void>>;
  stop(tag: string, services: readonly string[]): Promise<OpsResult<void>>;
  /** The running container of a service, by the compose labels; null when there is none. */
  containerId(service: string): Promise<string | null>;
  /** `kill -s HUP nats`: NATS re-reads nats.conf (contracts §11 e.29). */
  reloadNats(): Promise<OpsResult<void>>;
}

/** The one PostgreSQL cluster, as its superuser over the container's local socket. */
export interface ClusterDb {
  running(): Promise<boolean>;
  /** The v2_* databases of the cluster, by name. */
  databases(): Promise<OpsResult<string[]>>;
  /** Finished, not rolled back `_prisma_migrations` names, oldest first; [] when the table does not exist. */
  appliedMigrations(database: string): Promise<OpsResult<string[]>>;
  /** Started, never finished and not rolled back rows: a failed `prisma migrate deploy` leaves one, and every later
   *  deploy refuses (P3009) until it is marked rolled back; [] when the table does not exist. */
  failedMigrations(database: string): Promise<OpsResult<string[]>>;
  /** deploy/postgres/init/010-<svc>.sql with the role password (idempotent, contracts §11 b.7). */
  bootstrap(tag: string, service: DbServiceName, password: string): Promise<OpsResult<void>>;
  basebackup(toFile: string): Promise<OpsResult<number>>;
  pgDump(database: string, toFile: string): Promise<OpsResult<number>>;
}

/** The phone host stack of plan 05 (contracts §6.5(i)). */
export interface PhoneHost {
  installed(): Promise<boolean>;
  /** The directory name `current` points at, or null. */
  currentRelease(): Promise<string | null>;
  /** Copies an unpacked release into /opt/jeeta-phone/releases/<name> (root-owned, read-only). */
  stage(name: string, fromDir: string): Promise<OpsResult<void>>;
  migrate(name: string, direction: { up: true } | { downSteps: number }): Promise<OpsResult<void>>;
  appliedMigrations(): Promise<OpsResult<string[]>>;
  /** Switches `current` to <name> and restarts jeeta-phone.service. */
  activate(name: string): Promise<OpsResult<void>>;
  stop(): Promise<OpsResult<void>>;
}

export interface MonitorClient {
  /** GET http://127.0.0.1:4160/snapshot (contracts §6.6(g)), parsed with MonitorSnapshotSchema. */
  snapshot(): Promise<OpsResult<MonitorSnapshot>>;
}

export interface HostJobStore {
  read(job: HostJobName): Promise<HostJobStatus | null>;
  write(status: HostJobStatus): Promise<void>;
}

/** /opt/jeeta/releases/<tag>, /opt/jeeta/current and the state file (R5). */
export interface ReleaseStore {
  dir(tag: string): string;
  exists(tag: string): Promise<boolean>;
  readManifest(tag: string): Promise<OpsResult<ReleaseManifest>>;
  writeImagesOverride(tag: string, text: string): Promise<void>;
  /** `<release>/compose.env` (R4): the same image references for compose commands run by hand. */
  writeComposeEnv(tag: string, text: string): Promise<void>;
  /** deploy/env/<name>.env → /etc/jeeta/env/<name>.env, for every template of the release. */
  linkEnvFiles(tag: string): Promise<void>;
  /** The release's env templates (deploy/env/*.env.example, the dev template excluded). */
  envTemplates(tag: string): Promise<Array<{ name: string; text: string }>>;
  /** The machine's env file for a template name (`phone` → /etc/jeeta/phone/phone.env), or null. */
  machineEnv(name: string): Promise<string | null>;
  activate(tag: string): Promise<void>;
  readState(): Promise<OpsState>;
  writeState(s: OpsState): Promise<void>;
  /** Removes release directories other than `keep`. */
  prune(keep: readonly string[]): Promise<number>;
}

/** /etc/jeeta/nats/nats.conf rendered by a release's nats-provision image from the public keys (contracts §5.1). */
export interface NatsConfigStore {
  render(provisionImage: string): Promise<OpsResult<string>>;
  current(): Promise<string | null>;
  install(text: string): Promise<void>;
}

/** Plain files on the host (owner and mode explicit; content never logged). */
export interface FileSystem {
  readText(path: string): Promise<string | null>;
  writeAtomic(path: string, content: string | Uint8Array, opts: { mode: number; uid: number; gid: number }): Promise<void>;
  facts(path: string): Promise<FileFacts | null>;
  ensureDir(path: string, opts: { mode: number; uid: number; gid: number }): Promise<void>;
  list(dir: string): Promise<string[]>;
  sizeOf(path: string): Promise<number>;
  rename(from: string, to: string): Promise<void>;
  remove(path: string): Promise<void>;
  diskUsage(path: string): Promise<DiskUsage>;
  /** Numeric uid of a local user, or null when the user does not exist. */
  uidOf(user: string): Promise<number | null>;
}

export interface Random { hex(bytes: number): string; base64(bytes: number): string }

/** restic in its pinned container: the data repository and the erasure-log repository (R7). */
export type ResticRepo = 'data' | 'erasure';
export interface ResticSnapshot { id: string; time: string }
export interface Restic {
  init(repo: ResticRepo): Promise<OpsResult<'created' | 'exists'>>;
  backupFile(repo: ResticRepo, file: string, opts: { tag: string; stdinFilename: string; time: string }): Promise<OpsResult<ResticSnapshot>>;
  latest(repo: ResticRepo, tag: string): Promise<OpsResult<ResticSnapshot | null>>;
  forget(repo: ResticRepo, tag: string, policy: readonly string[], prune: boolean): Promise<OpsResult<void>>;
  dump(repo: ResticRepo, snapshotId: string, file: string, toFile: string): Promise<OpsResult<void>>;
  check(repo: ResticRepo, readDataSubset: string): Promise<OpsResult<void>>;
}

/** tar of the given paths, encrypted with age to the owner's recipient (spec §10.2). */
export interface SecretPackager {
  pack(paths: readonly string[], recipient: string, toFile: string): Promise<OpsResult<number>>;
  tarDir(dir: string, toFile: string): Promise<OpsResult<number>>;
}

/** The restore drill's throw-away PostgreSQL (labels jeeta-v2-drill=1, an internal network, no published port). */
export interface DrillSandbox {
  cleanup(): Promise<void>;
  restore(physicalTar: string): Promise<OpsResult<void>>;
  start(): Promise<OpsResult<void>>;
  /** The host name the drill's PostgreSQL has on the drill network. */
  readonly pgHost: string;
  query(database: string, sql: string): Promise<OpsResult<string>>;
  /** `node dist/composition/cli.js restore-hold` of the conversation image, on the drill network only. */
  runRestoreHold(conversationImage: string, databaseUrl: string, reason: string): Promise<OpsResult<void>>;
}

/** The live pg-data volume, for a real restore (spec §12.6). */
export interface PgDataVolume {
  /** Tars the current data directory into `saveTo`, then empties the volume. */
  saveAndWipe(saveTo: string): Promise<OpsResult<void>>;
  restore(physicalTar: string): Promise<OpsResult<void>>;
}

/** Host commands the audit reads (A1–A13); null when the command or file is not there. */
export interface HostProbe {
  command(file: string, args: readonly string[]): Promise<string | null>;
  file(path: string): Promise<string | null>;
  http(url: string): Promise<{ status: number; headers: Record<string, string>; body: string } | null>;
  containerFacts(): Promise<ContainerFacts[]>;
  /** `du -sb` of a path (null when missing) and the log size of every jeeta-v2 container. */
  du(path: string): Promise<number | null>;
  containerLogSizes(): Promise<Array<{ container: string; bytes: number }>>;
}
```

`v2/deploy/ops/test/unit/fake-machine.ts`:

```ts
// In-memory doubles of every ops port: one object that records each call as a short string ("compose.up auth", …),
// so a test can assert the exact order of what an ops use case did to the machine.
import { err, ok, type FakeClock } from '@jeeta/kernel';
import type { DbServiceName, HostJobName, HostJobStatus, MonitorSnapshot } from '@jeeta/contracts';
import { COMPOSE_PINNED_SERVICES, COMPOSE_RELEASE_SERVICES, digestRef, type ReleaseManifest } from '../../src/domain/release';
import type { ComposeServiceView } from '../../src/domain/compose';
import { EMPTY_STATE, type OpsState } from '../../src/domain/ops-state';
import type { DiskUsage } from '../../src/domain/backup-rules';
import type { FileFacts } from '../../src/domain/secrets';
import type {
  ClusterDb, ComposeStack, DrillSandbox, FileSystem, HostJobStore, ImageStore, ImageVerifier, Logger, MonitorClient,
  NatsConfigStore, OpsError, OpsResult, PgDataVolume, PhoneHost, Random, ReleaseStore, Restic, ResticRepo, ResticSnapshot, SecretPackager,
} from '../../src/application/ports';
import { opsError } from '../../src/application/ports';

/** Sleeps by moving the fake clock: the use case's waiting loops finish instantly in tests. */
export class InstantSleeper {
  constructor(private readonly clock: FakeClock) {}
  sleep(ms: number): Promise<void> {
    return this.clock.advance(ms);
  }
}

export const silentLogger: Logger = { info: () => undefined, warn: () => undefined, error: () => undefined };

const fail = (code: string): OpsResult<never> => err(opsError(code, `${code} (fake)`));
/** `signatures.set(ref, UNSIGNED)`: cosign finds no valid signature for that reference. */
export const UNSIGNED = 'UNSIGNED';

export class FakeMachine
  implements ImageVerifier, ImageStore, ComposeStack, ClusterDb, MonitorClient, HostJobStore, NatsConfigStore, FileSystem, Random, Restic,
    SecretPackager, DrillSandbox {
  calls: string[] = [];
  /** What `verify` answers per reference (default: the digest of a digest reference, or `tagDigest` for a tag). */
  signatures = new Map<string, string>();
  tagDigest = `sha256:${'f'.repeat(64)}`;
  manifests = new Map<string, ReleaseManifest>();
  envTemplatesByTag = new Map<string, Array<{ name: string; text: string }>>();
  machineEnvs = new Map<string, string>();
  migrations = new Map<string, string[]>();
  /** Migrations a migrate step applies when it runs (per compose service or 'phone'). */
  pendingMigrations = new Map<string, string[]>();
  /** Failed `_prisma_migrations` rows per database (a `prisma migrate resolve --rolled-back <name>` run removes one). */
  failedRows = new Map<string, string[]>();
  failing = new Set<string>();
  containerIds = new Map<string, number>();
  snapshots: Array<MonitorSnapshot | 'DOWN'> = [];
  lastSnapshot: MonitorSnapshot | null = null;
  state: OpsState = EMPTY_STATE;
  jobsByName = new Map<HostJobName, HostJobStatus>();
  natsConf: string | null = 'nats-conf-old';
  natsRendered = 'nats-conf-old';
  phoneInstalled = false;
  phoneCurrent: string | null = null;
  files = new Map<string, { content: string; facts: FileFacts }>();
  dirs = new Set<string>();
  users = new Map<string, number>([['root', 0], ['jeeta-phone', 998]]);
  disk: DiskUsage = { usedPct: 40, freeBytes: 500 * 1024 ** 3 };
  sizes = new Map<string, number>();
  resticSnapshots: Array<ResticSnapshot & { repo: ResticRepo; tag: string; file: string }> = [];
  queries = new Map<string, string>();
  private seq = 0;

  constructor(private readonly clock: FakeClock) {}

  private step(call: string): boolean {
    this.calls.push(call);
    return this.failing.has(call);
  }

  // ImageVerifier
  verify(ref: string, tag: string): Promise<OpsResult<string>> {
    if (this.step(`verify ${ref} ${tag}`)) return Promise.resolve(fail('SIGNATURE_INVALID'));
    const set = this.signatures.get(ref);
    if (set === UNSIGNED) return Promise.resolve(fail('SIGNATURE_INVALID'));
    if (set !== undefined) return Promise.resolve(ok(set));
    const at = ref.lastIndexOf('@');
    return Promise.resolve(ok(at >= 0 ? ref.slice(at + 1) : this.tagDigest));
  }
  // ImageStore
  pull(ref: string): Promise<OpsResult<void>> { return Promise.resolve(this.step(`pull ${ref}`) ? fail('PULL_FAILED') : ok(undefined)); }
  extract(ref: string, path: string, dest: string): Promise<OpsResult<void>> {
    return Promise.resolve(this.step(`extract ${ref} ${path} ${dest}`) ? fail('EXTRACT_FAILED') : ok(undefined));
  }
  removeUnused(prefix: string, keep: readonly string[]): Promise<number> { this.step(`images.removeUnused ${prefix} ${keep.length}`); return Promise.resolve(0); }

  // ComposeStack
  config(tag: string): Promise<OpsResult<ComposeServiceView[]>> {
    if (this.step(`compose.config ${tag}`)) return Promise.resolve(fail('COMPOSE_CONFIG_FAILED'));
    const m = this.manifests.get(tag);
    if (m === undefined) return Promise.resolve(fail('NO_MANIFEST'));
    return Promise.resolve(ok([...COMPOSE_RELEASE_SERVICES, ...COMPOSE_PINNED_SERVICES].map((name) => composeView(name, m))));
  }
  runOnce(tag: string, service: string): Promise<OpsResult<void>> {
    if (this.step(`compose.runOnce ${tag} ${service}`)) return Promise.resolve(fail('EXIT_1'));
    this.applyPending(service);
    return Promise.resolve(ok(undefined));
  }
  runCommand(tag: string, service: string, command: readonly string[]): Promise<OpsResult<void>> {
    if (this.step(`compose.run ${tag} ${service} ${command.join(' ')}`)) return Promise.resolve(fail('EXIT_1'));
    const steps = command.indexOf('--steps');
    if (steps >= 0) this.revert(service.replace(/-migrate$/, ''), Number(command[steps + 1]));
    const resolved = command.indexOf('--rolled-back');
    if (resolved >= 0) {
      const db = `v2_${service.replace(/-migrate$/, '')}`;
      this.failedRows.set(db, (this.failedRows.get(db) ?? []).filter((n) => n !== command[resolved + 1]));
    }
    return Promise.resolve(ok(undefined));
  }
  up(tag: string, services: readonly string[], wait: boolean): Promise<OpsResult<void>> {
    if (this.step(`compose.up ${tag} ${services.join(',')}${wait ? ' --wait' : ''}`)) return Promise.resolve(fail('UP_FAILED'));
    for (const s of services) if (!['postgres', 'nats'].includes(s) || !this.containerIds.has(s)) this.containerIds.set(s, ++this.seq);
    return Promise.resolve(ok(undefined));
  }
  stop(tag: string, services: readonly string[]): Promise<OpsResult<void>> {
    this.step(`compose.stop ${tag} ${services.join(',')}`);
    for (const s of services) this.containerIds.delete(s);
    return Promise.resolve(ok(undefined));
  }
  containerId(service: string): Promise<string | null> { const id = this.containerIds.get(service); return Promise.resolve(id === undefined ? null : `c${id}`); }
  reloadNats(): Promise<OpsResult<void>> { return Promise.resolve(this.step('compose.reloadNats') ? fail('HUP_FAILED') : ok(undefined)); }

  // ClusterDb
  running(): Promise<boolean> { return Promise.resolve(!this.failing.has('db.running')); }
  databases(): Promise<OpsResult<string[]>> {
    return Promise.resolve(this.step('db.databases') ? fail('PG_DUMP_FAILED') : ok([...this.migrations.keys()].sort()));
  }
  appliedMigrations(database: string): Promise<OpsResult<string[]>> {
    return Promise.resolve(ok([...(this.migrations.get(database) ?? [])]));
  }
  failedMigrations(database: string): Promise<OpsResult<string[]>> {
    return Promise.resolve(ok([...(this.failedRows.get(database) ?? [])]));
  }
  bootstrap(tag: string, service: DbServiceName, password: string): Promise<OpsResult<void>> {
    return Promise.resolve(this.step(`db.bootstrap ${service} ${password.length}`) ? fail('BOOTSTRAP_FAILED') : ok(undefined));
  }
  basebackup(toFile: string): Promise<OpsResult<number>> {
    if (this.step(`db.basebackup ${toFile}`)) return Promise.resolve(fail('PG_BASEBACKUP_FAILED'));
    this.writeFake(toFile, 'base'); return Promise.resolve(ok(4096));
  }
  pgDump(database: string, toFile: string): Promise<OpsResult<number>> {
    if (this.step(`db.dump ${database}`)) return Promise.resolve(fail('PG_DUMP_FAILED'));
    this.writeFake(toFile, database); return Promise.resolve(ok(1024));
  }

  // PhoneHost
  installed(): Promise<boolean> { return Promise.resolve(this.phoneInstalled); }
  currentRelease(): Promise<string | null> { return Promise.resolve(this.phoneCurrent); }
  stage(name: string, fromDir: string): Promise<OpsResult<void>> { return Promise.resolve(this.step(`phone.stage ${name} ${fromDir}`) ? fail('STAGE_FAILED') : ok(undefined)); }
  migrate(name: string, direction: { up: true } | { downSteps: number }): Promise<OpsResult<void>> {
    if ('up' in direction) {
      if (this.step(`phone.migrate ${name} up`)) return Promise.resolve(fail('EXIT_1'));
      this.applyPending('phone');
    } else {
      if (this.step(`phone.migrate ${name} down ${direction.downSteps}`)) return Promise.resolve(fail('EXIT_1'));
      this.revert('phone', direction.downSteps);
    }
    return Promise.resolve(ok(undefined));
  }
  activate(name: string): Promise<OpsResult<void>> {
    if (this.step(`phone.activate ${name}`)) return Promise.resolve(fail('ACTIVATE_FAILED'));
    this.phoneCurrent = name; return Promise.resolve(ok(undefined));
  }
  // PhoneHost.stop and ComposeStack.stop share the name: the phone's is `stopPhone` below, wired by `asPhone()`.
  stopPhone(): Promise<OpsResult<void>> { this.step('phone.stop'); return Promise.resolve(ok(undefined)); }

  // MonitorClient
  snapshot(): Promise<OpsResult<MonitorSnapshot>> {
    const next = this.snapshots.length > 1 ? this.snapshots.shift() : this.snapshots[0];
    if (next === undefined || next === 'DOWN') return Promise.resolve(fail('MONITOR_UNREACHABLE'));
    this.lastSnapshot = next;
    return Promise.resolve(ok(next));
  }

  // HostJobStore
  read(job: HostJobName): Promise<HostJobStatus | null> { return Promise.resolve(this.jobsByName.get(job) ?? null); }
  write(status: HostJobStatus): Promise<void> { this.jobsByName.set(status.job, status); return Promise.resolve(); }

  // ReleaseStore
  dir(tag: string): string { return `/opt/jeeta/releases/${tag}`; }
  exists(tag: string): Promise<boolean> { return Promise.resolve(this.dirs.has(this.dir(tag))); }
  readManifest(tag: string): Promise<OpsResult<ReleaseManifest>> {
    const m = this.manifests.get(tag);
    return Promise.resolve(m === undefined ? fail('NO_MANIFEST') : ok(m));
  }
  writeImagesOverride(tag: string): Promise<void> { this.step(`releases.writeImagesOverride ${tag}`); return Promise.resolve(); }
  writeComposeEnv(tag: string): Promise<void> { this.step(`releases.writeComposeEnv ${tag}`); return Promise.resolve(); }
  linkEnvFiles(tag: string): Promise<void> { this.step(`releases.linkEnvFiles ${tag}`); return Promise.resolve(); }
  envTemplates(tag: string): Promise<Array<{ name: string; text: string }>> { return Promise.resolve(this.envTemplatesByTag.get(tag) ?? []); }
  machineEnv(name: string): Promise<string | null> { return Promise.resolve(this.machineEnvs.get(name) ?? null); }
  activate_(tag: string): Promise<void> { this.step(`releases.activate ${tag}`); return Promise.resolve(); }
  readState(): Promise<OpsState> { return Promise.resolve(this.state); }
  writeState(s: OpsState): Promise<void> { this.step(`releases.writeState ${s.current?.tag ?? 'none'}`); this.state = s; return Promise.resolve(); }
  prune(keep: readonly string[]): Promise<number> { this.step(`releases.prune ${keep.join(',')}`); return Promise.resolve(0); }

  // NatsConfigStore
  render(image: string): Promise<OpsResult<string>> { return Promise.resolve(this.step(`nats.render ${image}`) ? fail('RENDER_FAILED') : ok(this.natsRendered)); }
  current(): Promise<string | null> { return Promise.resolve(this.natsConf); }
  install(text: string): Promise<void> { this.step(`nats.install ${text}`); this.natsConf = text; return Promise.resolve(); }

  // FileSystem
  readText(path: string): Promise<string | null> { return Promise.resolve(this.files.get(path)?.content ?? null); }
  writeAtomic(path: string, content: string | Uint8Array, o: { mode: number; uid: number; gid: number }): Promise<void> {
    this.step(`fs.write ${path} ${o.mode.toString(8)} ${o.uid}`);
    this.files.set(path, { content: typeof content === 'string' ? content : '<bytes>', facts: { uid: o.uid, gid: o.gid, mode: 0o100000 | o.mode, parentMode: 0o40700 } });
    return Promise.resolve();
  }
  facts(path: string): Promise<FileFacts | null> { return Promise.resolve(this.files.get(path)?.facts ?? null); }
  ensureDir(path: string, o: { mode: number; uid: number }): Promise<void> { this.step(`fs.ensureDir ${path} ${o.mode.toString(8)} ${o.uid}`); this.dirs.add(path); return Promise.resolve(); }
  list(dir: string): Promise<string[]> {
    const prefix = `${dir}/`;
    return Promise.resolve([...this.files.keys()].filter((p) => p.startsWith(prefix) && !p.slice(prefix.length).includes('/')).map((p) => p.slice(prefix.length)));
  }
  sizeOf(path: string): Promise<number> { return Promise.resolve(this.sizes.get(path) ?? 0); }
  rename(from: string, to: string): Promise<void> {
    this.step(`fs.rename ${from} ${to}`);
    const f = this.files.get(from); if (f !== undefined) { this.files.delete(from); this.files.set(to, f); }
    return Promise.resolve();
  }
  remove(path: string): Promise<void> { this.step(`fs.remove ${path}`); for (const k of [...this.files.keys()]) if (k === path || k.startsWith(`${path}/`)) this.files.delete(k); return Promise.resolve(); }
  diskUsage(): Promise<DiskUsage> { return Promise.resolve(this.disk); }
  uidOf(user: string): Promise<number | null> { return Promise.resolve(this.users.get(user) ?? null); }

  // Random
  hex(bytes: number): string { return 'ab'.repeat(bytes); }
  base64(bytes: number): string { return bytes === 32 ? 'A'.repeat(43) + '=' : 'A'.repeat(Math.ceil(bytes / 3) * 4); }

  // Restic
  init(repo: ResticRepo): Promise<OpsResult<'created' | 'exists'>> { return Promise.resolve(this.step(`restic.init ${repo}`) ? fail('RESTIC_FAILED') : ok('created')); }
  backupFile(repo: ResticRepo, file: string, o: { tag: string; stdinFilename: string; time: string }): Promise<OpsResult<ResticSnapshot>> {
    if (this.step(`restic.backup ${repo} ${o.tag} ${file}`)) return Promise.resolve(fail('RESTIC_FAILED'));
    const snap = { id: `s${++this.seq}`, time: `${o.time.replace(' ', 'T')}.000Z`, repo, tag: o.tag, file: o.stdinFilename };
    this.resticSnapshots.push(snap);
    return Promise.resolve(ok({ id: snap.id, time: snap.time }));
  }
  latest(repo: ResticRepo, tag: string): Promise<OpsResult<ResticSnapshot | null>> {
    if (this.step(`restic.latest ${repo} ${tag}`)) return Promise.resolve(fail('RESTIC_FAILED'));
    const all = this.resticSnapshots.filter((s) => s.repo === repo && s.tag === tag).sort((a, b) => a.time.localeCompare(b.time));
    const last = all[all.length - 1];
    return Promise.resolve(ok(last === undefined ? null : { id: last.id, time: last.time }));
  }
  forget(repo: ResticRepo, tag: string, policy: readonly string[], prune: boolean): Promise<OpsResult<void>> {
    return Promise.resolve(this.step(`restic.forget ${repo} ${tag} ${policy.join(' ')}${prune ? ' --prune' : ''}`) ? fail('RESTIC_FAILED') : ok(undefined));
  }
  dump(repo: ResticRepo, id: string, file: string, toFile: string): Promise<OpsResult<void>> {
    if (this.step(`restic.dump ${repo} ${id} ${file} ${toFile}`)) return Promise.resolve(fail('RESTIC_FAILED'));
    this.writeFake(toFile, file); return Promise.resolve(ok(undefined));
  }
  check(repo: ResticRepo, subset: string): Promise<OpsResult<void>> { return Promise.resolve(this.step(`restic.check ${repo} ${subset}`) ? fail('RESTIC_FAILED') : ok(undefined)); }

  // SecretPackager
  pack(paths: readonly string[], recipient: string, toFile: string): Promise<OpsResult<number>> {
    if (this.step(`pack ${paths.join(',')} ${recipient.slice(0, 8)} ${toFile}`)) return Promise.resolve(fail('SECRETS_BUNDLE_FAILED'));
    this.writeFake(toFile, 'age'); return Promise.resolve(ok(512));
  }
  tarDir(dir: string, toFile: string): Promise<OpsResult<number>> {
    if (this.step(`tar ${dir} ${toFile}`)) return Promise.resolve(fail('TAR_FAILED'));
    this.writeFake(toFile, 'tar'); return Promise.resolve(ok(2048));
  }

  // DrillSandbox (the drill's methods are prefixed in the call log)
  readonly pgHost = 'jeeta-v2-drill-pg';
  cleanup(): Promise<void> { this.step('drill.cleanup'); return Promise.resolve(); }
  restore(tar: string): Promise<OpsResult<void>> { return Promise.resolve(this.step(`drill.restore ${tar}`) ? fail('DRILL_RESTORE_FAILED') : ok(undefined)); }
  start(): Promise<OpsResult<void>> { return Promise.resolve(this.step('drill.start') ? fail('DRILL_RESTORE_FAILED') : ok(undefined)); }
  query(database: string, sql: string): Promise<OpsResult<string>> {
    this.calls.push(`drill.query ${database}`);
    for (const [k, v] of this.queries) if (sql.includes(k)) return Promise.resolve(ok(v));
    return Promise.resolve(ok(''));
  }
  runRestoreHold(image: string, url: string, reason: string): Promise<OpsResult<void>> {
    return Promise.resolve(this.step(`drill.restoreHold ${image} ${new URL(url).hostname} ${reason}`) ? fail('EXIT_1') : ok(undefined));
  }

  // PgDataVolume
  saveAndWipe(to: string): Promise<OpsResult<void>> { return Promise.resolve(this.step(`pgdata.saveAndWipe ${to}`) ? fail('SAVE_FAILED') : ok(undefined)); }
  restoreVolume(tar: string): Promise<OpsResult<void>> { return Promise.resolve(this.step(`pgdata.restore ${tar}`) ? fail('RESTORE_FAILED') : ok(undefined)); }

  // helpers
  private applyPending(step: string): void {
    const db = step === 'phone' ? 'v2_phone' : `v2_${step.replace(/-migrate$/, '')}`;
    const add = this.pendingMigrations.get(step) ?? [];
    this.migrations.set(db, [...(this.migrations.get(db) ?? []), ...add].sort());
  }
  private revert(svc: string, steps: number): void {
    const db = `v2_${svc}`;
    const now = [...(this.migrations.get(db) ?? [])].sort();
    this.migrations.set(db, now.slice(0, Math.max(0, now.length - steps)));
  }
  private writeFake(path: string, content: string): void {
    this.files.set(path, { content, facts: { uid: 0, gid: 0, mode: 0o100600, parentMode: 0o40700 } });
    this.sizes.set(path, content.length);
  }
  fail(call: string): this { this.failing.add(call); return this; }

  /** Views of the ports whose method names collide (PhoneHost.stop/activate, ReleaseStore.activate, PgDataVolume.restore). */
  asPhone(): PhoneHost {
    return { installed: () => this.installed(), currentRelease: () => this.currentRelease(), stage: (n, f) => this.stage(n, f), migrate: (n, dir) => this.migrate(n, dir),
      appliedMigrations: () => this.appliedMigrations('v2_phone'), activate: (n) => this.activate(n), stop: () => this.stopPhone() };
  }
  asReleases(): ReleaseStore {
    return { dir: (t) => this.dir(t), exists: (t) => this.exists(t), readManifest: (t) => this.readManifest(t), writeImagesOverride: (t) => this.writeImagesOverride(t),
      writeComposeEnv: (t) => this.writeComposeEnv(t), linkEnvFiles: (t) => this.linkEnvFiles(t), envTemplates: (t) => this.envTemplates(t), machineEnv: (n) => this.machineEnv(n), activate: (t) => this.activate_(t),
      readState: () => this.readState(), writeState: (s) => this.writeState(s), prune: (k) => this.prune(k) };
  }
  asPgData(): PgDataVolume { return { saveAndWipe: (t) => this.saveAndWipe(t), restore: (t) => this.restoreVolume(t) }; }
  asCompose(): ComposeStack {
    return { config: (t) => this.config(t), runOnce: (t, s) => this.runOnce(t, s), runCommand: (t, s, c) => this.runCommand(t, s, c), up: (t, s, w) => this.up(t, s, w),
      stop: (t, s) => this.stop(t, s), containerId: (s) => this.containerId(s), reloadNats: () => this.reloadNats() };
  }
  asDrill(): DrillSandbox {
    return { cleanup: () => this.cleanup(), restore: (t) => this.restore(t), start: () => this.start(), pgHost: this.pgHost, query: (db, sql) => this.query(db, sql),
      runRestoreHold: (i, u, r) => this.runRestoreHold(i, u, r) };
  }
  now(): string { return this.clock.wallNowIso(); }
}

/** The resolved compose view of a well-formed stack for manifest `m`. */
export function composeView(name: string, m: ReleaseManifest): ComposeServiceView {
  const app = ['gateway', 'auth', 'mail', 'conversation', 'agent', 'monitor'].includes(name);
  const release = (COMPOSE_RELEASE_SERVICES as readonly string[]).includes(name);
  const oneShot = name === 'nats-provision' || name.endsWith('-migrate');
  return {
    name,
    image: release ? digestRef(m.registry, name as (typeof COMPOSE_RELEASE_SERVICES)[number], m.images[name as (typeof COMPOSE_RELEASE_SERVICES)[number]]) : `docker.io/library/${name}@sha256:${'e'.repeat(64)}`,
    user: app ? '10110:10110' : null, readOnly: app, privileged: false, networkMode: 'jeeta-v2', pid: null, capAdd: [], devices: [],
    restart: oneShot ? 'no' : 'unless-stopped', publishedHostIps: app ? ['127.0.0.1'] : [], volumeSources: [],
    logging: { driver: 'json-file', maxSize: '20m', maxFile: '5' }, environment: {},
  };
}

export const opsErr = (code: string): OpsError => opsError(code, code);
```

`v2/deploy/ops/src/application/fetch-release.use-case.spec.ts`:

```ts
import { FakeClock } from '@jeeta/kernel';
import { digestRef, RELEASE_IMAGES } from '../domain/release';
import { FetchReleaseUseCase } from './fetch-release.use-case';
import { FakeMachine, UNSIGNED } from '../../test/unit/fake-machine';
import { d, sampleManifest } from '../../test/unit/fixtures';

const TAG = 'jeeta2-0.2.0';
function setup() {
  const fm = new FakeMachine(new FakeClock('2026-10-03T08:00:00.000Z'));
  fm.manifests.set(TAG, sampleManifest({ tag: TAG }, 'a'));
  const uc = new FetchReleaseUseCase({ verifier: fm, images: fm, releases: fm.asReleases(), registry: 'ghcr.io/acme' });
  return { fm, uc };
}

describe('fetch a release (spec §12.5 "özetlere çözer → her imzayı ve imzalayan kimliği doğrular → çeker")', () => {
  it('verifies the bundle by tag, unpacks it, verifies every image by digest, then pulls (the phone only when asked)', async () => {
    const { fm, uc } = setup();
    const r = await uc.execute(TAG, { pullPhone: false });
    expect(r).toEqual({ ok: true, value: { manifest: sampleManifest({ tag: TAG }, 'a'), bundleDigest: fm.tagDigest } });
    expect(fm.calls[0]).toBe(`verify ghcr.io/acme/jeeta-v2-deploy:${TAG} ${TAG}`);
    expect(fm.calls[1]).toBe(`pull ghcr.io/acme/jeeta-v2-deploy@${fm.tagDigest}`);
    expect(fm.calls[2]).toBe(`extract ghcr.io/acme/jeeta-v2-deploy@${fm.tagDigest} /bundle /opt/jeeta/releases/${TAG}`);
    const verifies = fm.calls.filter((c) => c.startsWith('verify'));
    expect(verifies).toHaveLength(RELEASE_IMAGES.length + 1);
    const lastVerify = fm.calls.lastIndexOf(verifies[verifies.length - 1] ?? '');
    const pulls = fm.calls.slice(lastVerify + 1);
    expect(pulls).toEqual(RELEASE_IMAGES.filter((n) => n !== 'phone').map((n) => `pull ${digestRef('ghcr.io/acme', n, d('a'))}`));
  });
  it('does not unpack a bundle it already holds, and pulls the phone image on a phone machine', async () => {
    const { fm, uc } = setup();
    fm.dirs.add(fm.dir(TAG));
    expect((await uc.execute(TAG, { pullPhone: true })).ok).toBe(true);
    expect(fm.calls.some((c) => c.startsWith('extract'))).toBe(false);
    expect(fm.calls).toContain(`pull ${digestRef('ghcr.io/acme', 'phone', d('a'))}`);
  });
  it('an unsigned bundle stops everything before a pull', async () => {
    const { fm, uc } = setup();
    fm.signatures.set(`ghcr.io/acme/jeeta-v2-deploy:${TAG}`, UNSIGNED);
    expect(await uc.execute(TAG, { pullPhone: false })).toMatchObject({ ok: false, error: { code: 'SIGNATURE_INVALID' } });
    expect(fm.calls).toEqual([`verify ghcr.io/acme/jeeta-v2-deploy:${TAG} ${TAG}`]);
  });
  it('one unsigned image or a signature over another digest stops before any image is pulled', async () => {
    const one = setup();
    one.fm.dirs.add(one.fm.dir(TAG));
    one.fm.signatures.set(digestRef('ghcr.io/acme', 'gateway', d('a')), UNSIGNED);
    expect(await one.uc.execute(TAG, { pullPhone: false })).toMatchObject({ ok: false, error: { code: 'SIGNATURE_INVALID' } });
    expect(one.fm.calls.some((c) => c.startsWith('pull'))).toBe(false);
    const other = setup();
    other.fm.dirs.add(other.fm.dir(TAG));
    other.fm.signatures.set(digestRef('ghcr.io/acme', 'monitor', d('a')), d('c'));
    expect(await other.uc.execute(TAG, { pullPhone: false })).toMatchObject({ ok: false, error: { code: 'SIGNATURE_MISMATCH' } });
    expect(other.fm.calls.some((c) => c.startsWith('pull'))).toBe(false);
  });
  it('refuses a release.json that names another tag or another registry, and a v-tag without a call', async () => {
    const tag = setup();
    tag.fm.manifests.set(TAG, sampleManifest({ tag: 'jeeta2-0.1.0' }, 'a'));
    expect(await tag.uc.execute(TAG, { pullPhone: false })).toMatchObject({ ok: false, error: { code: 'MANIFEST_MISMATCH' } });
    const registry = setup();
    registry.fm.manifests.set(TAG, sampleManifest({ tag: TAG, registry: 'ghcr.io/other' }, 'a'));
    expect(await registry.uc.execute(TAG, { pullPhone: false })).toMatchObject({ ok: false, error: { code: 'MANIFEST_MISMATCH' } });
    const v = setup();
    expect(await v.uc.execute('v2-0.2.0', { pullPhone: false })).toMatchObject({ ok: false, error: { code: 'FIRES_V1_DEPLOY' } });
    expect(v.fm.calls).toEqual([]);
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run: `pnpm --filter @jeeta/ops exec jest --config jest.config.cjs src/application/fetch-release.use-case.spec.ts`
Expected: FAIL — `Cannot find module './fetch-release.use-case' from 'src/application/fetch-release.use-case.spec.ts'`.

- [ ] **Step 3: Implement**

`v2/deploy/ops/src/application/fetch-release.use-case.ts`:

```ts
// v2/deploy/ops/src/application/fetch-release.use-case.ts — the first half of update.sh (spec §12.5 "açık bir sürüm
// etiketi alır → özetlere çözer → her imzayı ve imzalayan kimliği doğrular → çeker"): nothing on the machine changes
// unless every image of the release is signed by the v2 workflow for exactly this tag.
import { err, ok } from '@jeeta/kernel';
import { BUNDLE_IMAGE, checkReleaseTag, digestRef, RELEASE_IMAGES, tagRef, type ReleaseManifest } from '../domain/release';
import { opsError, type ImageStore, type ImageVerifier, type OpsResult, type ReleaseStore } from './ports';

export interface FetchReleaseDeps { verifier: ImageVerifier; images: ImageStore; releases: ReleaseStore; registry: string }
export interface FetchedRelease { manifest: ReleaseManifest; bundleDigest: string }

export class FetchReleaseUseCase {
  constructor(private readonly d: FetchReleaseDeps) {}

  /** Verifies the bundle by tag and every image by digest, then pulls them (`pullPhone` false: the phone image is
   *  pulled only on a machine with the phone host stack). */
  async execute(tag: string, opts: { pullPhone: boolean }): Promise<OpsResult<FetchedRelease>> {
    const { d } = this;
    const tagProblem = checkReleaseTag(tag);
    if (tagProblem !== null) return err(opsError(tagProblem, `${tag} is not a v2 release tag (jeeta2-<semver>, never v…)`));
    const bundleDigest = await d.verifier.verify(tagRef(d.registry, BUNDLE_IMAGE, tag), tag);
    if (!bundleDigest.ok) return bundleDigest;
    if (!(await d.releases.exists(tag))) {
      const bundle = digestRef(d.registry, BUNDLE_IMAGE, bundleDigest.value);
      const pulled = await d.images.pull(bundle);
      if (!pulled.ok) return pulled;
      const extracted = await d.images.extract(bundle, '/bundle', d.releases.dir(tag));
      if (!extracted.ok) return extracted;
    }
    const manifest = await d.releases.readManifest(tag);
    if (!manifest.ok) return manifest;
    const m = manifest.value;
    if (m.tag !== tag || m.registry !== d.registry) {
      return err(opsError('MANIFEST_MISMATCH', `release.json names ${m.tag} at ${m.registry}, not ${tag} at ${d.registry}`));
    }
    for (const name of RELEASE_IMAGES) {
      const verified = await d.verifier.verify(digestRef(m.registry, name, m.images[name]), tag);
      if (!verified.ok) return verified;
      if (verified.value !== m.images[name]) {
        return err(opsError('SIGNATURE_MISMATCH', `${name}: the signature covers ${verified.value}, release.json says ${m.images[name]}`));
      }
    }
    for (const name of RELEASE_IMAGES) {
      if (name === 'phone' && !opts.pullPhone) continue;
      const pulled = await d.images.pull(digestRef(m.registry, name, m.images[name]));
      if (!pulled.ok) return pulled;
    }
    return ok({ manifest: m, bundleDigest: bundleDigest.value });
  }
}
```

- [ ] **Step 4: Run it and see it pass**

Run: `pnpm --filter @jeeta/ops exec jest --config jest.config.cjs src/application/fetch-release.use-case.spec.ts && pnpm typecheck && pnpm lint`
Expected: `Tests: 5 passed, 5 total`; type-check and lint silent.

- [ ] **Step 5: Commit**

```bash
cd ..
git add v2/deploy/ops/src/application/ports.ts v2/deploy/ops/src/application/fetch-release.use-case.ts v2/deploy/ops/src/application/fetch-release.use-case.spec.ts v2/deploy/ops/test/unit/fake-machine.ts
git commit -m "feat(v2-ops): fetch a release only after every signature is verified for exactly its tag"
cd v2
```

---

### Task 8: `update.sh`'s orchestration — verify, migrate, restart in order, wait for green, or roll back

Spec §12.5 (the whole sequence; no timer; at most 180 s for green; otherwise the downs of the migrations just applied and the previous image), §11.2 ("Migrasyon … ayrı tek seferlik adımda çalışır; monitör bu adımı görür"; "Güncelleme betiği, imajı geri almadan önce az önce uygulanan migrasyonların `down.sql`'ini çalıştırır"), §12.1 (the phone: "güncelleme betiği uygulamayı imajdan çıkarıp birimi yeniden başlatır ve bir önceki sürümü geri dönüş için saklar"); contracts §9.4 (`update.sh` writes `migrate-<svc>.json` and `nats-provision.json`), §9.5, §6.5(i) "Updates", D225, R4, R5, R11.

The sequence `UpdateUseCase.execute` follows, each step stopping the run on failure:

0. An update that stopped half-way (power loss, a killed process, a crash — its `pending` record is still in `state.json`) is rolled back first, whatever tag was asked for: the migrations it applied are recomputed from the `before` lists it recorded, every app service it may have restarted is stopped and the previous release started; the run ends `UPDATE_ROLLED_BACK: UPDATE_INTERRUPTED: …` and the operator runs `update.sh` again. The record is written before the first change to the machine and before each phase (NATS, restarts, the phone), and dropped by the promotion or by the rollback.
1. The tag is a v2 release tag; `--first-install` only on an empty machine, otherwise only on an installed one; the active tag is a no-op.
2. `FetchReleaseUseCase` (Task 7): every signature verified, then pulled — nothing on the machine changed before this point.
3. The machine fits the release: env files against the templates (a missing required key stops the update), `images.yaml` and `compose.env` written and env files linked, the resolved compose configuration checked (Task 2), the secret files checked (Task 12).
4. PostgreSQL up; the bootstrap pair of every database service run again (idempotent — a release may add a service); `nats.conf` rendered by the release's `nats-provision` image and, when it changed, installed and NATS reloaded (`HUP`); NATS up; `nats-provision` run as a one-shot step (status file `nats-provision`).
5. The phone release unpacked and staged (phone machines only); every migrate step run as a one-shot step, the monitor's first (status files `migrate-<svc>`), recording exactly which migrations each one applied.
6. The services restarted one by one in `APP_RESTART_ORDER` (monitor first: it is the judge), then `cloudflared`, then the phone unit.
7. At most 180 s for the monitor's snapshot to show every restarted service green on a new instance.
8. Green: the release becomes current, the old one previous, older release directories and images are removed. Not green (or any failure after step 4): stop what restarted, run the `down` of exactly this update's migrations (newest service first, refused when the history changed underneath), mark a migration that failed half-way rolled back (`prisma migrate resolve --rolled-back <name>` with the service's migrate image — otherwise every later `migrate deploy` refuses with P3009; the phone's is reported for the runbook), restore the previous `nats.conf`, start the previous release, bring back the phone release that ran before (also the hand-installed one of a first install), wait for it.

**Files:**
- Create: `v2/deploy/ops/src/application/update.use-case.ts`
- Test: `v2/deploy/ops/src/application/update.use-case.spec.ts`

**Interfaces:**
- Consumes: Tasks 1–7 — `checkComposeConfig`, `renderComposeEnv`, `renderImagesOverride`, `compareEnv`, `driftBlocks`, `envFileKeys`, `parseEnvTemplate`, `startedStatus`, `finishedStatus`, `JobOutcome`, `clearPending`, `keptTags`, `promote`, `OpsState`, `PendingUpdate`, `APP_RESTART_ORDER`, `MIGRATE_STEP`, `MIGRATION_ORDER`, `checkReleaseTag`, `digestRef`, `ReleaseManifest`, `passwordOfUrl`, `SECRET_FILES`, `downSteps`, `evaluateGreen`, `GREEN_POLL_MS`, `GREEN_WAIT_MS`, `instancesOf`, `newlyApplied`, `FetchReleaseUseCase`, the ports; plan 01a — `Clock`, `Sleeper`, `DB_SERVICE_NAMES`; plan 01b — the migrate images' `node_modules/.bin/jeeta-migrate-down --migrations prisma/migrations --url-env DATABASE_URL --steps N` (contracts §11 c.10, D81: `--url-env` falls back to `DATABASE_URL_FILE`); plan 05 — `jeeta-phone migrate up|down --steps N` with `JEETA_PHONE_RELEASE_DIR`.
- Produces: `interface UpdateDeps { verifier; images; compose; db; phone; monitor; jobs; releases; nats; files; clock; sleeper; logger; registry: string; secretProblems: () => Promise<string[]> }`, `interface UpdateInput { tag; firstInstall; rehearseRollback? }`, `interface UpdateReport { tag; outcome: 'UPDATED' | 'ALREADY_ACTIVE' | 'ROLLED_BACK'; applied: Partial<Record<DbServiceName, string[]>>; restarted: string[]; problems: string[] }`, `class UpdateUseCase { execute(input): Promise<OpsResult<UpdateReport>> }` (error codes: `NOT_A_RELEASE_TAG`, `FIRES_V1_DEPLOY`, `ALREADY_INSTALLED`, `NOT_INSTALLED`, the fetch codes, `ENV_DRIFT`, `COMPOSE_INVALID`, `SECRETS_INVALID`, `UPDATE_ROLLED_BACK` with the cause's code first in the message — `UPDATE_INTERRUPTED` when it rolled back an update that had stopped half-way).

- [ ] **Step 1: Write the failing test**

`v2/deploy/ops/src/application/update.use-case.spec.ts`:

```ts
import { FakeClock } from '@jeeta/kernel';
import { digestRef } from '../domain/release';
import { databaseUrl } from '../domain/secrets';
import { UpdateUseCase, type UpdateDeps } from './update.use-case';
import { FakeMachine, InstantSleeper, silentLogger, UNSIGNED } from '../../test/unit/fake-machine';
import { BOOT_A, BOOT_B, d, sampleManifest, snapshot } from '../../test/unit/fixtures';

const OLD = 'jeeta2-0.1.0';
const NEW = 'jeeta2-0.2.0';
const BASE = '20261002000000_baseline';
const ADD = '20261010120000_add_column';
const APPS = ['monitor', 'auth', 'mail', 'conversation', 'agent', 'gateway'];

function world(opts: { firstInstall?: boolean; phone?: boolean } = {}) {
  const clock = new FakeClock('2026-10-03T08:00:00.000Z');
  const fm = new FakeMachine(clock);
  fm.manifests.set(OLD, sampleManifest({ tag: OLD }, 'b'));
  fm.manifests.set(NEW, sampleManifest({ tag: NEW }, 'a'));
  fm.dirs.add(fm.dir(NEW));
  fm.envTemplatesByTag.set(NEW, [{ name: 'monitor', text: 'NATS_URL=nats://nats:4222\n#MONITOR_TIMESYNC_FLAG_FILE=\n' }, { name: 'phone', text: 'NATS_URL=nats://127.0.0.1:4222\n' }]);
  fm.machineEnvs.set('monitor', 'NATS_URL=nats://nats:4222\n');
  fm.machineEnvs.set('phone', 'NATS_URL=nats://127.0.0.1:4222\n');
  for (const svc of ['auth', 'mail', 'conversation', 'agent', 'monitor'] as const) {
    fm.files.set(`/etc/jeeta/secrets/${svc}/database_url`, { content: databaseUrl(svc, 'ab'.repeat(24), 'compose'), facts: { uid: 1, gid: 1, mode: 0o100400, parentMode: 0o40700 } });
    fm.migrations.set(`v2_${svc}`, [BASE]);
  }
  fm.files.set('/etc/jeeta/phone/secrets/database-url', { content: databaseUrl('phone', 'ab'.repeat(24), 'host'), facts: { uid: 998, gid: 998, mode: 0o100400, parentMode: 0o40700 } });
  fm.migrations.set('v2_phone', [BASE]);
  if (opts.firstInstall !== true) {
    fm.state = { v: 1, current: { tag: OLD, bundleDigest: d('b'), installedAt: '2026-10-01T08:00:00.000Z', phoneRelease: opts.phone === true ? OLD : null }, previous: null, lastPruneAt: null };
    for (const s of ['postgres', 'nats', 'cloudflared', ...APPS]) fm.containerIds.set(s, 100 + fm.containerIds.size);
  }
  fm.phoneInstalled = opts.phone === true;
  fm.snapshots = [snapshot({ boot: BOOT_A, instanceSuffix: '1' }), snapshot({ boot: BOOT_B, instanceSuffix: '2' })];
  const deps: UpdateDeps = {
    verifier: fm, images: fm, compose: fm.asCompose(), db: fm, phone: fm.asPhone(), monitor: fm, jobs: fm, releases: fm.asReleases(), nats: fm,
    files: fm, clock, sleeper: new InstantSleeper(clock), logger: silentLogger, registry: 'ghcr.io/acme', secretProblems: () => Promise.resolve([]),
  };
  return { fm, clock, deps, uc: new UpdateUseCase(deps) };
}
const at = (calls: string[], prefix: string): number => {
  const i = calls.findIndex((c) => c.startsWith(prefix));
  if (i < 0) throw new Error(`no call starting "${prefix}" in:\n${calls.join('\n')}`);
  return i;
};

describe('update.sh (spec §12.5)', () => {
  it('verifies every signature before pulling, migrates the judge first, restarts in order, waits for green, promotes', async () => {
    const { fm, uc } = world();
    fm.pendingMigrations.set('auth-migrate', [ADD]);
    const r = await uc.execute({ tag: NEW, firstInstall: false });
    expect(r).toEqual({ ok: true, value: { tag: NEW, outcome: 'UPDATED', applied: { monitor: [], auth: [ADD], mail: [], conversation: [], agent: [] }, restarted: APPS, problems: [] } });
    const c = fm.calls;
    expect(at(c, 'verify ghcr.io/acme/jeeta-v2-deploy:jeeta2-0.2.0 jeeta2-0.2.0')).toBe(0);
    const lastVerify = c.map((x, i) => (x.startsWith('verify') ? i : -1)).reduce((a, b) => Math.max(a, b));
    expect(lastVerify).toBeLessThan(at(c, 'pull '));
    expect(c.filter((x) => x.startsWith('verify'))).toHaveLength(14);
    expect(at(c, 'releases.writeComposeEnv jeeta2-0.2.0')).toBeLessThan(at(c, 'compose.config jeeta2-0.2.0'));
    expect(at(c, 'compose.up jeeta2-0.2.0 postgres --wait')).toBeLessThan(at(c, 'db.bootstrap auth'));
    expect(at(c, 'compose.runOnce jeeta2-0.2.0 nats-provision')).toBeLessThan(at(c, 'compose.runOnce jeeta2-0.2.0 monitor-migrate'));
    expect(at(c, 'compose.runOnce jeeta2-0.2.0 monitor-migrate')).toBeLessThan(at(c, 'compose.runOnce jeeta2-0.2.0 auth-migrate'));
    expect(at(c, 'compose.runOnce jeeta2-0.2.0 agent-migrate')).toBeLessThan(at(c, 'compose.up jeeta2-0.2.0 monitor'));
    for (let i = 1; i < APPS.length; i++) expect(at(c, `compose.up jeeta2-0.2.0 ${APPS[i - 1]}`)).toBeLessThan(at(c, `compose.up jeeta2-0.2.0 ${APPS[i]}`));
    expect(at(c, 'compose.up jeeta2-0.2.0 gateway')).toBeLessThan(at(c, 'releases.activate jeeta2-0.2.0'));
    expect(fm.state.current?.tag).toBe(NEW);
    expect(fm.state.previous?.tag).toBe(OLD);
    expect(c).toContain('releases.prune jeeta2-0.2.0,jeeta2-0.1.0');
    expect(fm.jobsByName.get('migrate-auth')).toMatchObject({ lastErrorCode: null, lastOkAt: '2026-10-03T08:00:00.000Z' });
    expect(fm.jobsByName.get('nats-provision')).toMatchObject({ lastErrorCode: null });
  });

  it('refuses a tag that would fire v1’s deploy before touching anything', async () => {
    const { fm, uc } = world();
    expect(await uc.execute({ tag: 'v2-0.2.0', firstInstall: false })).toMatchObject({ ok: false, error: { code: 'FIRES_V1_DEPLOY' } });
    expect(fm.calls).toEqual([]);
  });

  it('one unsigned image: nothing is pulled and nothing changes', async () => {
    const { fm, uc } = world();
    fm.signatures.set(digestRef('ghcr.io/acme', 'mail', d('a')), UNSIGNED);
    expect(await uc.execute({ tag: NEW, firstInstall: false })).toMatchObject({ ok: false, error: { code: 'SIGNATURE_INVALID' } });
    expect(fm.calls.filter((c) => !c.startsWith('verify'))).toEqual([]);
    expect(fm.state.current?.tag).toBe(OLD);
  });

  it('a signature over another digest than release.json is refused', async () => {
    const { fm, uc } = world();
    fm.signatures.set(digestRef('ghcr.io/acme', 'agent', d('a')), d('c'));
    expect(await uc.execute({ tag: NEW, firstInstall: false })).toMatchObject({ ok: false, error: { code: 'SIGNATURE_MISMATCH' } });
    expect(fm.calls.some((c) => c.startsWith('pull'))).toBe(false);
  });

  it('a bundle whose release.json names another tag is refused', async () => {
    const { fm, uc } = world();
    fm.manifests.set(NEW, sampleManifest({ tag: OLD }, 'a'));
    expect(await uc.execute({ tag: NEW, firstInstall: false })).toMatchObject({ ok: false, error: { code: 'MANIFEST_MISMATCH' } });
  });

  it('a missing env key stops the update before any migration', async () => {
    const { fm, uc } = world();
    fm.envTemplatesByTag.set(NEW, [{ name: 'monitor', text: 'NATS_URL=x\nMONITOR_PROBE_EMAIL_DAILY_SEND_LIMIT=2000\n' }]);
    const r = await uc.execute({ tag: NEW, firstInstall: false });
    expect(r).toMatchObject({ ok: false, error: { code: 'ENV_DRIFT', message: 'monitor: missing [MONITOR_PROBE_EMAIL_DAILY_SEND_LIMIT] duplicated [] secret-looking []' } });
    expect(fm.calls.some((c) => c.startsWith('compose.runOnce'))).toBe(false);
  });

  it('a failed migration reverts the ones already applied, newest service first, marks the failed one rolled back, and restarts nothing', async () => {
    const { fm, uc } = world();
    fm.pendingMigrations.set('monitor-migrate', [ADD]);
    fm.pendingMigrations.set('auth-migrate', [ADD]);
    fm.fail(`compose.runOnce ${NEW} mail-migrate`);
    fm.failedRows.set('v2_mail', ['20261010130000_broken']);   // what `prisma migrate deploy` leaves behind when it fails
    const r = await uc.execute({ tag: NEW, firstInstall: false });
    expect(r).toMatchObject({ ok: false, error: { code: 'UPDATE_ROLLED_BACK' } });
    if (!r.ok) expect(r.error.message).toMatch(/^MIGRATE_FAILED: migrate-mail/);
    if (!r.ok) expect(r.error.message).not.toContain('| rollback:');
    const downs = fm.calls.filter((c) => c.includes('jeeta-migrate-down'));
    expect(downs).toEqual([
      `compose.run ${NEW} auth-migrate node_modules/.bin/jeeta-migrate-down --migrations prisma/migrations --url-env DATABASE_URL --steps 1`,
      `compose.run ${NEW} monitor-migrate node_modules/.bin/jeeta-migrate-down --migrations prisma/migrations --url-env DATABASE_URL --steps 1`,
    ]);
    expect(fm.calls).toContain(`compose.run ${NEW} mail-migrate node_modules/.bin/prisma migrate resolve --rolled-back 20261010130000_broken --config prisma.config.ts`);
    expect(fm.failedRows.get('v2_mail')).toEqual([]);
    expect(fm.migrations.get('v2_auth')).toEqual([BASE]);
    expect(fm.calls.some((c) => c.startsWith(`compose.up ${NEW} monitor`))).toBe(false);
    expect(fm.state.current?.tag).toBe(OLD);
    expect(fm.state.pending).toBeUndefined();
    expect(fm.jobsByName.get('migrate-mail')).toMatchObject({ lastErrorCode: 'MIGRATE_FAILED' });
  });

  it('an update that stopped half-way (power loss, a killed process) is rolled back by the next run before anything else', async () => {
    const { fm, deps } = world();
    fm.pendingMigrations.set('auth-migrate', [ADD]);
    const crashing = { ...fm.asCompose(), up: (t: string, s: readonly string[], w: boolean) => (t === NEW && s[0] === 'auth' ? Promise.reject(new Error('power lost')) : fm.up(t, s, w)) };
    await expect(new UpdateUseCase({ ...deps, compose: crashing }).execute({ tag: NEW, firstInstall: false })).rejects.toThrow('power lost');
    expect(fm.state.pending).toMatchObject({ tag: NEW, restarting: true, before: { auth: [BASE] } });
    expect(fm.migrations.get('v2_auth')).toEqual([BASE, ADD]);
    const r = await new UpdateUseCase(deps).execute({ tag: 'jeeta2-0.3.0', firstInstall: false });
    expect(r).toMatchObject({ ok: false, error: { code: 'UPDATE_ROLLED_BACK' } });
    if (!r.ok) expect(r.error.message).toMatch(/^UPDATE_INTERRUPTED: the update to jeeta2-0\.2\.0 stopped half-way/);
    expect(fm.calls.some((c) => c.includes('jeeta2-0.3.0'))).toBe(false);
    expect(fm.migrations.get('v2_auth')).toEqual([BASE]);
    expect(fm.calls).toContain(`compose.stop ${NEW} ${APPS.join(',')}`);
    expect(fm.calls).toContain(`compose.up ${OLD} ${APPS.join(',')}`);
    expect(fm.state.pending).toBeUndefined();
    expect(fm.state.current?.tag).toBe(OLD);
  });

  it('a rollback brings back the phone release that ran before — also the hand-installed one of a first install', async () => {
    const { fm, uc } = world({ firstInstall: true, phone: true });
    fm.phoneCurrent = '0.1.0-m1';
    fm.snapshots = ['DOWN', snapshot({ boot: BOOT_B, instanceSuffix: '2', notGreen: ['phone'] })];
    const r = await uc.execute({ tag: NEW, firstInstall: true });
    expect(r).toMatchObject({ ok: false, error: { code: 'UPDATE_ROLLED_BACK' } });
    expect(fm.calls.filter((c) => c.startsWith('phone.'))).toEqual([
      `phone.stage ${NEW} ${fm.dir(NEW)}.phone`, `phone.migrate ${NEW} up`, `phone.activate ${NEW}`, 'phone.stop', 'phone.activate 0.1.0-m1',
    ]);
    expect(fm.phoneCurrent).toBe('0.1.0-m1');
  });

  it('not green within 180 s: stops what restarted, runs the downs, starts the previous release', async () => {
    const { fm, clock, uc } = world();
    fm.pendingMigrations.set('conversation-migrate', [ADD]);
    fm.snapshots = [snapshot({ boot: BOOT_A, instanceSuffix: '1' }), snapshot({ boot: BOOT_B, instanceSuffix: '2', notGreen: ['auth'] })];
    const start = clock.monotonicMs();
    const r = await uc.execute({ tag: NEW, firstInstall: false });
    expect(r).toMatchObject({ ok: false, error: { code: 'UPDATE_ROLLED_BACK' } });
    if (!r.ok) expect(r.error.message).toContain('NOT_GREEN: auth NOT_GREEN');
    expect(clock.monotonicMs() - start).toBeGreaterThanOrEqual(178_000);
    const c = fm.calls;
    expect(at(c, `compose.stop ${NEW} ${APPS.join(',')}`)).toBeLessThan(at(c, `compose.run ${NEW} conversation-migrate`));
    expect(at(c, `compose.run ${NEW} conversation-migrate`)).toBeLessThan(at(c, `compose.up ${OLD} ${APPS.join(',')}`));
    expect(fm.migrations.get('v2_conversation')).toEqual([BASE]);
    expect(fm.state.current?.tag).toBe(OLD);
  });

  it('a changed nats.conf is installed and reloaded, and restored on rollback', async () => {
    const { fm, uc } = world();
    fm.natsRendered = 'nats-conf-new';
    fm.fail(`compose.runOnce ${NEW} nats-provision`);
    await uc.execute({ tag: NEW, firstInstall: false });
    expect(fm.calls.filter((c) => c.startsWith('nats.install') || c === 'compose.reloadNats')).toEqual([
      'nats.install nats-conf-new', 'compose.reloadNats', 'nats.install nats-conf-old', 'compose.reloadNats',
    ]);
    expect(fm.jobsByName.get('nats-provision')).toMatchObject({ lastErrorCode: 'PROVISION_FAILED' });
  });

  it('with the phone host: stages and migrates the phone last, activates it after the containers, waits for it too', async () => {
    const { fm, uc } = world({ phone: true });
    fm.pendingMigrations.set('phone', [ADD]);
    const r = await uc.execute({ tag: NEW, firstInstall: false });
    expect(r).toMatchObject({ ok: true, value: { restarted: [...APPS, 'phone'], applied: { phone: [ADD] } } });
    const c = fm.calls;
    expect(at(c, `extract ghcr.io/acme/jeeta-v2-phone@${d('a')} /app`)).toBeLessThan(at(c, `phone.stage ${NEW}`));
    expect(at(c, `compose.runOnce ${NEW} agent-migrate`)).toBeLessThan(at(c, `phone.migrate ${NEW} up`));
    expect(at(c, `compose.up ${NEW} cloudflared`)).toBeLessThan(at(c, `phone.activate ${NEW}`));
    expect(fm.state.current?.phoneRelease).toBe(NEW);
  });

  it('a first install bootstraps the databases, starts everything and accepts any instance', async () => {
    const { fm, uc } = world({ firstInstall: true });
    fm.snapshots = ['DOWN', snapshot({ boot: BOOT_B, instanceSuffix: '7' })];
    const r = await uc.execute({ tag: NEW, firstInstall: true });
    expect(r).toMatchObject({ ok: true, value: { outcome: 'UPDATED', restarted: APPS } });
    expect(fm.calls.filter((c) => c.startsWith('db.bootstrap'))).toEqual(['db.bootstrap auth 48', 'db.bootstrap mail 48', 'db.bootstrap conversation 48', 'db.bootstrap agent 48', 'db.bootstrap monitor 48']);
    expect(fm.state).toMatchObject({ current: { tag: NEW }, previous: null });
  });

  it('a rehearsal updates, then rolls back although green came', async () => {
    const { fm, uc } = world();
    fm.pendingMigrations.set('agent-migrate', [ADD]);
    const r = await uc.execute({ tag: NEW, firstInstall: false, rehearseRollback: true });
    expect(r).toMatchObject({ ok: false, error: { code: 'UPDATE_ROLLED_BACK' } });
    if (!r.ok) expect(r.error.message).toMatch(/^REHEARSAL/);
    expect(fm.migrations.get('v2_agent')).toEqual([BASE]);
    expect(fm.state.current?.tag).toBe(OLD);
  });

  it('the active tag is a no-op; --first-install on an installed machine is refused', async () => {
    const { fm, uc } = world();
    expect(await uc.execute({ tag: OLD, firstInstall: false })).toMatchObject({ ok: true, value: { outcome: 'ALREADY_ACTIVE' } });
    expect(await uc.execute({ tag: NEW, firstInstall: true })).toMatchObject({ ok: false, error: { code: 'ALREADY_INSTALLED' } });
    expect(fm.calls).toEqual([]);
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run: `pnpm --filter @jeeta/ops exec jest --config jest.config.cjs src/application/update.use-case.spec.ts`
Expected: FAIL — `Cannot find module './update.use-case' from 'src/application/update.use-case.spec.ts'`.

- [ ] **Step 3: Implement**

`v2/deploy/ops/src/application/update.use-case.ts`:

```ts
// v2/deploy/ops/src/application/update.use-case.ts — update.sh (spec §12.5): an explicit release tag → digests → every
// signature and signer verified → pull → one-shot migrations → ordered restarts → at most 180 s for the monitor's
// green → otherwise the downs of exactly the migrations it applied and the previous images. Operator-run only.
import { err, ok, type Clock, type Sleeper } from '@jeeta/kernel';
import { DB_SERVICE_NAMES, type DbServiceName, type HostJobName, type ServiceName } from '@jeeta/contracts';
import { checkComposeConfig, renderComposeEnv, renderImagesOverride } from '../domain/compose';
import { compareEnv, driftBlocks, envFileKeys, parseEnvTemplate } from '../domain/env-file';
import { finishedStatus, startedStatus, type JobOutcome } from '../domain/host-job';
import { clearPending, keptTags, promote, type OpsState, type PendingUpdate } from '../domain/ops-state';
import { APP_RESTART_ORDER, checkReleaseTag, digestRef, MIGRATE_STEP, MIGRATION_ORDER, type ReleaseManifest } from '../domain/release';
import { passwordOfUrl, SECRET_FILES } from '../domain/secrets';
import { downSteps, evaluateGreen, GREEN_POLL_MS, GREEN_WAIT_MS, instancesOf, newlyApplied, type GreenTarget, type GreenWait } from '../domain/update-rules';
import { FetchReleaseUseCase } from './fetch-release.use-case';
import {
  opsError, type ClusterDb, type ComposeStack, type FileSystem, type HostJobStore, type ImageStore, type ImageVerifier,
  type Logger, type MonitorClient, type NatsConfigStore, type OpsError, type OpsResult, type PhoneHost, type ReleaseStore,
} from './ports';

export interface UpdateDeps {
  verifier: ImageVerifier; images: ImageStore; compose: ComposeStack; db: ClusterDb; phone: PhoneHost; monitor: MonitorClient;
  jobs: HostJobStore; releases: ReleaseStore; nats: NatsConfigStore; files: FileSystem; clock: Clock; sleeper: Sleeper; logger: Logger;
  /** ghcr.io/<owner> from /etc/jeeta/ops/ops.env. */
  registry: string;
  /** Checks the secret files of the stack (SecretsUseCase.check); a non-empty list stops the update. */
  secretProblems: () => Promise<string[]>;
}
export interface UpdateInput {
  tag: string;
  firstInstall: boolean;
  /** Rehearsal of the rollback path (runbook "migrasyon geri alma"): update, then roll back as if green never came. */
  rehearseRollback?: boolean;
}
export interface UpdateReport { tag: string; outcome: 'UPDATED' | 'ALREADY_ACTIVE' | 'ROLLED_BACK'; applied: Partial<Record<DbServiceName, string[]>>; restarted: string[]; problems: string[] }

const MIGRATE_DOWN = (steps: number): string[] =>
  ['node_modules/.bin/jeeta-migrate-down', '--migrations', 'prisma/migrations', '--url-env', 'DATABASE_URL', '--steps', String(steps)];
/** A migration Prisma recorded as started but never finished blocks every later `migrate deploy` (P3009). Its SQL ran in
 *  one implicit transaction and was undone by PostgreSQL; only the row remains, and this marks it rolled back. */
const PRISMA_RESOLVE_ROLLED_BACK = (name: string): string[] =>
  ['node_modules/.bin/prisma', 'migrate', 'resolve', '--rolled-back', name, '--config', 'prisma.config.ts'];

interface Progress {
  natsBefore: string | null;
  natsChanged: boolean;
  /** Applied migrations of each database before this update (the `pending` record keeps them). */
  before: Partial<Record<DbServiceName, string[]>>;
  applied: Partial<Record<DbServiceName, string[]>>;
  /** The ordered restarts began. */
  restarting: boolean;
  restarted: string[];
  /** The phone release that ran before this update (null: no phone host stack, or none active). */
  phoneBefore: string | null;
  phoneActivated: boolean;
}

export class UpdateUseCase {
  constructor(private readonly d: UpdateDeps) {}

  async execute(input: UpdateInput): Promise<OpsResult<UpdateReport>> {
    const { d } = this;
    const tagProblem = checkReleaseTag(input.tag);
    if (tagProblem !== null) return err(opsError(tagProblem, `${input.tag} is not a v2 release tag (jeeta2-<semver>, never v…)`));
    const state = await d.releases.readState();
    // 0. An update that stopped half-way (power loss, a killed process) is rolled back before anything else happens.
    if (state.pending !== undefined) return this.recoverInterrupted(state, state.pending);
    if (input.firstInstall && state.current !== null) return err(opsError('ALREADY_INSTALLED', `${state.current.tag} is installed; run without --first-install`));
    if (!input.firstInstall && state.current === null) return err(opsError('NOT_INSTALLED', 'nothing is installed yet; run with --first-install'));
    if (state.current?.tag === input.tag) {
      return ok({ tag: input.tag, outcome: 'ALREADY_ACTIVE', applied: {}, restarted: [], problems: [] });
    }

    // 1. Resolve the tag to digests and verify every signature before anything changes (spec §12.5, contracts §9.6).
    const phoneInstalled = await d.phone.installed();
    const fetched = await new FetchReleaseUseCase(d).execute(input.tag, { pullPhone: phoneInstalled });
    if (!fetched.ok) return fetched;
    const m = fetched.value.manifest;
    const bundleDigest = fetched.value.bundleDigest;

    // 2. The machine must fit the release: env files, the resolved compose file, the secret files.
    const drift = await this.envDrift(input.tag, phoneInstalled);
    if (drift.length > 0) return err(opsError('ENV_DRIFT', drift.join('; ')));
    await d.releases.writeImagesOverride(input.tag, renderImagesOverride(m));
    await d.releases.writeComposeEnv(input.tag, renderComposeEnv(m, '/etc/jeeta'));
    await d.releases.linkEnvFiles(input.tag);
    const config = await d.compose.config(input.tag);
    if (!config.ok) return config;
    const composeProblems = checkComposeConfig(config.value, m);
    if (composeProblems.length > 0) return err(opsError('COMPOSE_INVALID', composeProblems.join('; ')));
    const secretProblems = await d.secretProblems();
    if (secretProblems.length > 0) return err(opsError('SECRETS_INVALID', secretProblems.join('; ')));

    // 3. Postgres and the databases (idempotent bootstrap, so a release may add a service), NATS and its topology.
    const before = instancesOf(await this.snapshotOrNull());
    const upPg = await d.compose.up(input.tag, ['postgres'], true);
    if (!upPg.ok) return upPg;
    for (const svc of DB_SERVICE_NAMES) {
      if (svc === 'phone' && !phoneInstalled) continue;
      const pw = await this.dbPassword(svc);
      if (pw === null) return err(opsError('SECRETS_INVALID', `the database URL of ${svc} is missing or malformed`));
      const boot = await d.db.bootstrap(input.tag, svc, pw);
      if (!boot.ok) return boot;
    }
    const migrationsBefore: Partial<Record<DbServiceName, string[]>> = {};
    for (const svc of MIGRATION_ORDER) {
      if (svc === 'phone' && !phoneInstalled) continue;
      const applied = svc === 'phone' ? await d.phone.appliedMigrations() : await d.db.appliedMigrations(`v2_${svc}`);
      if (!applied.ok) return applied;
      migrationsBefore[svc] = applied.value;
    }
    const progress: Progress = {
      natsBefore: await d.nats.current(), natsChanged: false, before: migrationsBefore, applied: {}, restarting: false, restarted: [],
      phoneBefore: phoneInstalled ? await d.phone.currentRelease() : null, phoneActivated: false,
    };
    // From here on the machine changes: a crash leaves this record, and the next run rolls the update back first.
    await this.savePending(input, progress);
    const rendered = await d.nats.render(digestRef(m.registry, 'nats-provision', m.images['nats-provision']));
    if (!rendered.ok) return this.rollback(input, state, progress, rendered.error);
    if (rendered.value !== progress.natsBefore) {
      progress.natsChanged = true;
      await this.savePending(input, progress);
      await d.nats.install(rendered.value);
      if ((await d.compose.containerId('nats')) !== null) {
        const reloaded = await d.compose.reloadNats();
        if (!reloaded.ok) return this.rollback(input, state, progress, reloaded.error);
      }
    }
    const upNats = await d.compose.up(input.tag, ['nats'], true);
    if (!upNats.ok) return this.rollback(input, state, progress, upNats.error);
    const provisioned = await this.job('nats-provision', () => d.compose.runOnce(input.tag, 'nats-provision'), 'PROVISION_FAILED');
    if (!provisioned.ok) return this.rollback(input, state, progress, provisioned.error);

    // 4. One-shot migrations, judge first (spec §11.2: a separate step the monitor sees).
    const phoneName = input.tag;
    if (phoneInstalled) {
      const work = `${d.releases.dir(input.tag)}.phone`;
      await d.files.remove(work);
      const unpacked = await d.images.extract(digestRef(m.registry, 'phone', m.images.phone), '/app', work);
      if (!unpacked.ok) return this.rollback(input, state, progress, unpacked.error);
      const staged = await d.phone.stage(phoneName, work);
      await d.files.remove(work);
      if (!staged.ok) return this.rollback(input, state, progress, staged.error);
    }
    for (const svc of MIGRATION_ORDER) {
      const step = MIGRATE_STEP[svc];
      if (step.kind === 'phone-host' && !phoneInstalled) continue;
      const job = `migrate-${svc}` as HostJobName;
      const ran = await this.job(job, () => (step.kind === 'compose' ? d.compose.runOnce(input.tag, step.service) : d.phone.migrate(phoneName, { up: true })), 'MIGRATE_FAILED');
      const after = svc === 'phone' ? await d.phone.appliedMigrations() : await d.db.appliedMigrations(`v2_${svc}`);
      if (after.ok) {
        const diff = newlyApplied(migrationsBefore[svc] ?? [], after.value);
        if (diff.ok) progress.applied[svc] = diff.names;
        else return this.rollback(input, state, progress, opsError('MIGRATION_HISTORY_CHANGED', `${svc}: ${diff.reason}`));
      }
      if (!ran.ok) return this.rollback(input, state, progress, ran.error);
      if (!after.ok) return this.rollback(input, state, progress, after.error);
    }

    // 5. Ordered restarts: a service whose container changed must come back green on its new instance.
    progress.restarting = true;
    await this.savePending(input, progress);
    const targets: GreenTarget[] = [];
    for (const svc of APP_RESTART_ORDER) {
      const idBefore = await d.compose.containerId(svc);
      const up = await d.compose.up(input.tag, [svc], false);
      if (!up.ok) {
        // compose may have replaced the container before it failed: the rollback stops it and starts the previous image.
        progress.restarted.push(svc);
        return this.rollback(input, state, progress, up.error);
      }
      const idAfter = await d.compose.containerId(svc);
      if (input.firstInstall || idAfter !== idBefore) {
        progress.restarted.push(svc);
        targets.push({ service: svc, instanceBefore: input.firstInstall ? null : (before.instances[svc] ?? null) });
      }
    }
    const edge = await d.compose.up(input.tag, ['cloudflared'], false);
    if (!edge.ok) return this.rollback(input, state, progress, edge.error);
    if (phoneInstalled) {
      progress.phoneActivated = true;
      await this.savePending(input, progress);
      const activated = await d.phone.activate(phoneName);
      if (!activated.ok) return this.rollback(input, state, progress, activated.error);
      progress.restarted.push('phone');
      targets.push({ service: 'phone', instanceBefore: input.firstInstall ? null : (before.instances.phone ?? null) });
    }

    // 6. At most 180 s for green (spec §12.5; `unknown` does not block, D225).
    const waits = await this.waitGreen(targets, before.boot);
    if (input.rehearseRollback === true) return this.rollback(input, state, progress, opsError('REHEARSAL', 'rollback rehearsal requested'));
    if (waits.length > 0) {
      return this.rollback(input, state, progress, opsError('NOT_GREEN', waits.map((w) => `${w.service} ${w.reason}`).join(', ')));
    }

    // 7. Done: the new release is current, the old one is the rollback target; older releases and images go. The state is
    //    read again: a backup job may have recorded its prune meanwhile (a second writer of state.json).
    const installed = { tag: input.tag, bundleDigest, installedAt: d.clock.wallNowIso(), phoneRelease: phoneInstalled ? phoneName : null };
    const next = promote(await d.releases.readState(), installed);
    await d.releases.activate(input.tag);
    await d.releases.writeState(next);
    await d.releases.prune(keptTags(next));
    const keepDigests = await this.keptDigests(next, m);
    await d.images.removeUnused(`${d.registry}/jeeta-v2-`, keepDigests);
    d.logger.info('update done', { tag: input.tag, restarted: progress.restarted });
    return ok({ tag: input.tag, outcome: 'UPDATED', applied: progress.applied, restarted: progress.restarted, problems: [] });
  }

  /** Stop what restarted, run the downs of exactly this update's migrations (newest service first), mark a migration that
   *  failed half-way rolled back, restore nats.conf, then start the previous release and the phone release that ran
   *  before (spec §12.5; the downs come before the old images, contracts §3.4). Drops the `pending` record last. */
  private async rollback(input: UpdateInput, state: OpsState, p: Progress, cause: OpsError): Promise<OpsResult<UpdateReport>> {
    const { d } = this;
    d.logger.error('update failed, rolling back', { tag: input.tag, code: cause.code });
    const problems: string[] = [];
    const appServices = p.restarted.filter((s) => s !== 'phone');
    if (appServices.length > 0) {
      const stopped = await d.compose.stop(input.tag, appServices);
      if (!stopped.ok) problems.push(`stop: ${stopped.error.message}`);
    }
    if (p.phoneActivated) {
      const stopped = await d.phone.stop();
      if (!stopped.ok) problems.push(`phone stop: ${stopped.error.message}`);
    }
    for (const svc of [...MIGRATION_ORDER].reverse()) {
      const ours = p.applied[svc] ?? [];
      if (ours.length === 0) continue;
      const now = svc === 'phone' ? await d.phone.appliedMigrations() : await d.db.appliedMigrations(`v2_${svc}`);
      if (!now.ok) { problems.push(`${svc}: ${now.error.message}`); continue; }
      const steps = downSteps(now.value, ours);
      if (!steps.ok) { problems.push(`${svc}: ${steps.reason}; revert by hand (runbook release-and-update.md)`); continue; }
      const step = MIGRATE_STEP[svc];
      const down = step.kind === 'compose'
        ? await d.compose.runCommand(input.tag, step.service, MIGRATE_DOWN(steps.steps))
        : await d.phone.migrate(input.tag, { downSteps: steps.steps });
      if (!down.ok) problems.push(`${svc} down: ${down.error.message}`);
    }
    for (const svc of MIGRATION_ORDER) {
      if (p.before[svc] === undefined) continue;
      const failed = await d.db.failedMigrations(`v2_${svc}`);
      if (!failed.ok) { problems.push(`${svc}: ${failed.error.message}`); continue; }
      const step = MIGRATE_STEP[svc];
      for (const name of failed.value) {
        if (step.kind !== 'compose') { problems.push(`phone: the failed migration ${name} stays recorded; mark it rolled back by hand (runbook release-and-update.md §3)`); continue; }
        const resolved = await d.compose.runCommand(input.tag, step.service, PRISMA_RESOLVE_ROLLED_BACK(name));
        if (!resolved.ok) problems.push(`${svc} resolve ${name}: ${resolved.error.message}`);
      }
    }
    if (p.natsChanged && p.natsBefore !== null) {
      await d.nats.install(p.natsBefore);
      if ((await d.compose.containerId('nats')) !== null) {
        const reloaded = await d.compose.reloadNats();
        if (!reloaded.ok) problems.push(`nats reload: ${reloaded.error.message}`);
      }
    }
    const prev = input.firstInstall ? null : state.current;
    const startPrevious = prev !== null && prev.tag !== input.tag && appServices.length > 0;
    if (startPrevious) {
      const up = await d.compose.up(prev.tag, appServices, false);
      if (!up.ok) problems.push(`previous release: ${up.error.message}`);
    }
    if (p.phoneActivated && p.phoneBefore !== null && p.phoneBefore !== input.tag) {
      const back = await d.phone.activate(p.phoneBefore);
      if (!back.ok) problems.push(`previous phone release: ${back.error.message}`);
    }
    if (startPrevious) {
      const targets: GreenTarget[] = appServices.map((service) => ({ service: service as ServiceName, instanceBefore: null }));
      const waits = await this.waitGreen(targets, null);
      if (waits.length > 0) problems.push(`previous release not green: ${waits.map((w) => `${w.service} ${w.reason}`).join(', ')}`);
    }
    await d.releases.writeState(clearPending(await d.releases.readState()));
    return err(opsError('UPDATE_ROLLED_BACK', `${cause.code}: ${cause.message}${problems.length > 0 ? ` | rollback: ${problems.join('; ')}` : ''}`));
  }

  /** Step 0: an earlier update stopped half-way. What it applied is recomputed from the `before` lists it recorded (a
   *  crash during a migrate step leaves no other trace); every app service it may have restarted is treated as restarted. */
  private async recoverInterrupted(state: OpsState, pending: PendingUpdate): Promise<OpsResult<UpdateReport>> {
    const { d } = this;
    d.logger.warn('an earlier update stopped half-way; rolling it back first', { tag: pending.tag });
    const notes: string[] = [];
    const pg = await d.compose.up(pending.tag, ['postgres'], true);
    if (!pg.ok) notes.push(`postgres: ${pg.error.message}`);
    const applied: Partial<Record<DbServiceName, string[]>> = {};
    for (const svc of MIGRATION_ORDER) {
      const before = pending.before[svc];
      if (before === undefined) continue;
      const now = svc === 'phone' ? await d.phone.appliedMigrations() : await d.db.appliedMigrations(`v2_${svc}`);
      if (!now.ok) { notes.push(`${svc}: ${now.error.message}`); continue; }
      const diff = newlyApplied(before, now.value);
      if (diff.ok) applied[svc] = diff.names;
      else notes.push(`${svc}: ${diff.reason}`);
    }
    const progress: Progress = {
      natsBefore: pending.natsBefore, natsChanged: pending.natsChanged, before: pending.before, applied,
      restarting: pending.restarting, restarted: pending.restarting ? [...APP_RESTART_ORDER] : [],
      phoneBefore: pending.phoneBefore, phoneActivated: pending.phoneActivated,
    };
    return this.rollback({ tag: pending.tag, firstInstall: pending.firstInstall }, clearPending(state), progress, opsError('UPDATE_INTERRUPTED',
      `the update to ${pending.tag} stopped half-way and was rolled back${notes.length > 0 ? ` (${notes.join('; ')})` : ''}; run update.sh again`));
  }

  /** Records the update in progress in state.json (R5), read fresh so another writer's change survives. */
  private async savePending(input: UpdateInput, p: Progress): Promise<void> {
    const pending: PendingUpdate = {
      tag: input.tag, firstInstall: input.firstInstall, natsBefore: p.natsBefore, natsChanged: p.natsChanged, before: p.before,
      restarting: p.restarting, phoneBefore: p.phoneBefore, phoneActivated: p.phoneActivated,
    };
    await this.d.releases.writeState({ ...clearPending(await this.d.releases.readState()), pending });
  }

  private async waitGreen(targets: readonly GreenTarget[], bootBefore: string | null): Promise<GreenWait[]> {
    const { d } = this;
    if (targets.length === 0) return [];
    const deadline = d.clock.monotonicMs() + GREEN_WAIT_MS;
    let waits: GreenWait[] = targets.map((t) => ({ service: t.service, reason: 'NOT_REPORTED' }));
    for (;;) {
      const snap = await d.monitor.snapshot();
      if (snap.ok) {
        waits = evaluateGreen(snap.value, targets, bootBefore);
        if (waits.length === 0) return [];
      }
      if (d.clock.monotonicMs() + GREEN_POLL_MS > deadline) return waits;
      await d.sleeper.sleep(GREEN_POLL_MS);
    }
  }

  private async job(job: HostJobName, run: () => Promise<OpsResult<void>>, code: 'MIGRATE_FAILED' | 'PROVISION_FAILED'): Promise<OpsResult<void>> {
    const { d } = this;
    const prev = await d.jobs.read(job);
    await d.jobs.write(startedStatus(prev, job, d.clock.wallNowIso()));
    const r = await run();
    const outcome: JobOutcome = r.ok ? { ok: true } : { ok: false, code };
    await d.jobs.write(finishedStatus(await d.jobs.read(job), job, d.clock.wallNowIso(), outcome));
    return r.ok ? r : err(opsError(code, `${job}: ${r.error.message}`));
  }

  private async envDrift(tag: string, phoneInstalled: boolean): Promise<string[]> {
    const problems: string[] = [];
    for (const t of await this.d.releases.envTemplates(tag)) {
      if (t.name === 'phone' && !phoneInstalled) continue;
      const actual = await this.d.releases.machineEnv(t.name);
      const drift = compareEnv(t.name, parseEnvTemplate(t.text, `${t.name}.env.example`), actual === null ? [] : envFileKeys(actual, t.name));
      if (actual === null) problems.push(`${t.name}: the machine has no env file (jeeta-ops env init)`);
      else if (driftBlocks(drift)) problems.push(`${t.name}: missing [${drift.missing.join(', ')}] duplicated [${drift.duplicated.join(', ')}] secret-looking [${drift.secretLooking.join(', ')}]`);
      if (drift.unknown.length > 0) this.d.logger.warn('env key unknown to the release', { file: t.name, keys: drift.unknown });
    }
    return problems;
  }

  private async dbPassword(svc: DbServiceName): Promise<string | null> {
    const def = SECRET_FILES.find((s) => s.secret.kind === 'database-url' && s.secret.service === svc);
    if (def === undefined) return null;
    const url = await this.d.files.readText(def.path);
    return url === null ? null : passwordOfUrl(svc, url.trim());
  }

  private async snapshotOrNull() {
    const snap = await this.d.monitor.snapshot();
    return snap.ok ? snap.value : null;
  }

  private async keptDigests(next: OpsState, m: ReleaseManifest): Promise<string[]> {
    const digests = new Set(Object.values(m.images));
    if (next.previous !== null) {
      const prev = await this.d.releases.readManifest(next.previous.tag);
      if (prev.ok) for (const v of Object.values(prev.value.images)) digests.add(v);
    }
    return [...digests];
  }
}
```

- [ ] **Step 4: Run it and see it pass**

Run: `pnpm --filter @jeeta/ops exec jest --config jest.config.cjs src/application/update.use-case.spec.ts && pnpm typecheck && pnpm lint`
Expected: `Tests: 15 passed, 15 total` — among them "verifies every signature before pulling, migrates the judge first, restarts in order, waits for green, promotes", "one unsigned image: nothing is pulled and nothing changes", "a failed migration reverts the ones already applied, newest service first, marks the failed one rolled back, and restarts nothing", "an update that stopped half-way (power loss, a killed process) is rolled back by the next run before anything else", "a rollback brings back the phone release that ran before — also the hand-installed one of a first install", "not green within 180 s: stops what restarted, runs the downs, starts the previous release" (the fake clock advances at least 178 000 ms), "a changed nats.conf is installed and reloaded, and restored on rollback"; type-check and lint silent.

- [ ] **Step 5: Commit**

```bash
cd ..
git add v2/deploy/ops/src/application/update.use-case.ts v2/deploy/ops/src/application/update.use-case.spec.ts
git commit -m "feat(v2-ops): update a release in order and roll back with down.sql when it is not green in 180 s"
cd v2
```

---

### Task 9: The release job — build, push, manifest, bundle, sign

Spec §12.5 ("CI her servisin imajını üretir, işleme özetiyle etiketler ve imzalar (cosign, anahtarsız)"), §13.3 (`jeeta2-*` tags; the tagged commit must be on `main`), T14; contracts §9.6 with R1, R2. The CI job of Task 20 runs this use case: every image of `RELEASE_IMAGES` is built from its Dockerfile target and pushed under `:<tag>` and `:<commit>`; the digests go into `release.json`; the deploy bundle is built around that file; only then is every digest signed — a release with a failed build is never half-signed.

**Files:**
- Create: `v2/deploy/ops/src/application/release.use-case.ts`
- Test: `v2/deploy/ops/src/application/release.use-case.spec.ts`

**Interfaces:**
- Consumes: Task 1 — `BUNDLE_IMAGE`, `checkReleaseTag`, `digestRef`, `IMAGE_BUILDS`, `imageRepository`, `RELEASE_IMAGES`, `ReleaseManifestSchema`, `tagRef`, `AnyImageName`, `ReleaseManifest`; Task 7 — `opsError`, `FileSystem`, `Logger`, `OpsResult`, `FakeMachine`, `silentLogger`.
- Produces: `interface ImageBuilder { build(name, spec, refs): Promise<OpsResult<string>> }`, `interface ImageSigner { sign(ref): Promise<OpsResult<void>> }`, `interface GitInfo { isOnMain(commit): Promise<boolean> }`, `interface ReleaseDeps { builder; signer; git; files; clock; logger; manifestPath; builds? }`, `interface ReleaseInput { tag; commit; registry }`, `class ReleaseUseCase { execute(input): Promise<OpsResult<{ manifest: ReleaseManifest; bundleDigest: string }>> }` (codes `FIRES_V1_DEPLOY`, `NOT_A_RELEASE_TAG`, `NOT_ON_MAIN`, `BUILD_FAILED`, `MANIFEST_INVALID`, `SIGN_FAILED`).

- [ ] **Step 1: Write the failing test**

`v2/deploy/ops/src/application/release.use-case.spec.ts`:

```ts
import { err, FakeClock, ok } from '@jeeta/kernel';
import { RELEASE_IMAGES } from '../domain/release';
import { opsError } from './ports';
import { ReleaseUseCase, type ImageBuilder, type ImageSigner } from './release.use-case';
import { FakeMachine, silentLogger } from '../../test/unit/fake-machine';

const COMMIT = '0123456789abcdef0123456789abcdef01234567';
const digestOf = (n: number): string => `sha256:${n.toString(16).padStart(64, '0')}`;

function setup(opts: { onMain?: boolean; failBuild?: string } = {}) {
  const clock = new FakeClock('2026-10-03T09:00:00.000Z');
  const fm = new FakeMachine(clock);
  let n = 0;
  const builder: ImageBuilder = {
    build: (name, spec, refs) => {
      fm.calls.push(`build ${name} ${spec.target} ${refs.join(' ')}`);
      return Promise.resolve(name === opts.failBuild ? err(opsError('BUILD_FAILED', name)) : ok(digestOf(++n)));
    },
  };
  const signer: ImageSigner = { sign: (ref) => { fm.calls.push(`sign ${ref}`); return Promise.resolve(ok(undefined)); } };
  const uc = new ReleaseUseCase({
    builder, signer, git: { isOnMain: () => Promise.resolve(opts.onMain ?? true) }, files: fm, clock, logger: silentLogger,
    manifestPath: 'deploy/bundle/release.json',
  });
  return { fm, uc };
}

describe('release job (spec §12.5, §13.3; contracts §9.6)', () => {
  it('pushes every image, writes release.json, builds the bundle around it, then signs every digest', async () => {
    const { fm, uc } = setup();
    const r = await uc.execute({ tag: 'jeeta2-0.2.0', commit: COMMIT, registry: 'ghcr.io/acme' });
    expect(r.ok).toBe(true);
    if (!r.ok) return;
    expect(r.value.bundleDigest).toBe(digestOf(RELEASE_IMAGES.length + 1));
    const c = fm.calls;
    expect(c[0]).toBe(`build auth runtime ghcr.io/acme/jeeta-v2-auth:jeeta2-0.2.0 ghcr.io/acme/jeeta-v2-auth:${COMMIT}`);
    const manifestAt = c.indexOf('fs.write deploy/bundle/release.json 644 -1');
    expect(manifestAt).toBe(RELEASE_IMAGES.length);
    expect(c[manifestAt + 1]).toMatch(/^build deploy bundle /);
    expect(c.slice(manifestAt + 2)).toHaveLength(RELEASE_IMAGES.length + 1);
    expect(c.slice(manifestAt + 2).every((x) => /^sign ghcr\.io\/acme\/jeeta-v2-[a-z-]+@sha256:[0-9a-f]{64}$/.test(x))).toBe(true);
    expect(JSON.parse(fm.files.get('deploy/bundle/release.json')?.content ?? '{}')).toMatchObject({ v: 1, tag: 'jeeta2-0.2.0', commit: COMMIT, images: { phone: digestOf(12) } });
  });
  it('never releases a v-tag, a commit off main, or half a release', async () => {
    expect(await setup().uc.execute({ tag: 'v2-0.2.0', commit: COMMIT, registry: 'ghcr.io/acme' })).toMatchObject({ ok: false, error: { code: 'FIRES_V1_DEPLOY' } });
    const off = setup({ onMain: false });
    expect(await off.uc.execute({ tag: 'jeeta2-0.2.0', commit: COMMIT, registry: 'ghcr.io/acme' })).toMatchObject({ ok: false, error: { code: 'NOT_ON_MAIN' } });
    expect(off.fm.calls).toEqual([]);
    const broken = setup({ failBuild: 'mail' });
    expect(await broken.uc.execute({ tag: 'jeeta2-0.2.0', commit: COMMIT, registry: 'ghcr.io/acme' })).toMatchObject({ ok: false, error: { code: 'BUILD_FAILED' } });
    expect(broken.fm.calls.some((x) => x.startsWith('sign') || x.startsWith('fs.write'))).toBe(false);
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run: `pnpm --filter @jeeta/ops exec jest --config jest.config.cjs src/application/release.use-case.spec.ts`
Expected: FAIL — `Cannot find module './release.use-case' from 'src/application/release.use-case.spec.ts'`.

- [ ] **Step 3: Implement**

`v2/deploy/ops/src/application/release.use-case.ts`:

```ts
// v2/deploy/ops/src/application/release.use-case.ts — the release job of .github/workflows/v2-ci.yml (spec §12.5, §13.3,
// T14; contracts §9.6): on a pushed `jeeta2-<version>` tag of a commit on main, build and push every image, write
// release.json with their digests, build the deploy bundle around it, then sign every digest with cosign keyless.
import { err, ok, type Clock } from '@jeeta/kernel';
import {
  BUNDLE_IMAGE, checkReleaseTag, digestRef, IMAGE_BUILDS, imageRepository, RELEASE_IMAGES, ReleaseManifestSchema, tagRef,
  type AnyImageName, type ReleaseManifest,
} from '../domain/release';
import { opsError, type FileSystem, type Logger, type OpsResult } from './ports';

export interface ImageBuilder {
  /** Builds one Dockerfile target from v2/, pushes it under every reference, returns the pushed manifest digest. */
  build(name: AnyImageName, spec: { dockerfile: string; target: string }, refs: readonly string[]): Promise<OpsResult<string>>;
}
export interface ImageSigner { sign(ref: string): Promise<OpsResult<void>> }
export interface GitInfo { isOnMain(commit: string): Promise<boolean> }
export interface ReleaseDeps {
  builder: ImageBuilder; signer: ImageSigner; git: GitInfo; files: FileSystem; clock: Clock; logger: Logger;
  /** Where the deploy bundle's Dockerfile picks release.json up: v2/deploy/bundle/release.json (never committed). */
  manifestPath: string;
  builds?: Readonly<Record<AnyImageName, { dockerfile: string; target: string }>>;
}
export interface ReleaseInput { tag: string; commit: string; registry: string }

export class ReleaseUseCase {
  constructor(private readonly d: ReleaseDeps) {}

  async execute(input: ReleaseInput): Promise<OpsResult<{ manifest: ReleaseManifest; bundleDigest: string }>> {
    const { d } = this;
    const builds = d.builds ?? IMAGE_BUILDS;
    const tagProblem = checkReleaseTag(input.tag);
    if (tagProblem !== null) return err(opsError(tagProblem, `${input.tag} is not a v2 release tag`));
    if (!(await d.git.isOnMain(input.commit))) return err(opsError('NOT_ON_MAIN', `${input.commit} is not on main: release tags go on merged commits only`));
    const refsOf = (name: AnyImageName): string[] => [tagRef(input.registry, name, input.tag), `${imageRepository(input.registry, name)}:${input.commit}`];
    const images: Record<string, string> = {};
    for (const name of RELEASE_IMAGES) {
      const built = await d.builder.build(name, builds[name], refsOf(name));
      if (!built.ok) return built;
      images[name] = built.value;
      d.logger.info('image pushed', { name, digest: built.value });
    }
    const manifest = ReleaseManifestSchema.safeParse({
      v: 1, tag: input.tag, commit: input.commit, createdAt: d.clock.wallNowIso(), registry: input.registry, images,
    });
    if (!manifest.success) return err(opsError('MANIFEST_INVALID', manifest.error.issues.map((i) => i.path.join('.')).join(', ')));
    await d.files.writeAtomic(d.manifestPath, `${JSON.stringify(manifest.data, null, 2)}\n`, { mode: 0o644, uid: -1, gid: -1 });
    const bundle = await d.builder.build(BUNDLE_IMAGE, builds[BUNDLE_IMAGE], refsOf(BUNDLE_IMAGE));
    if (!bundle.ok) return bundle;
    for (const name of RELEASE_IMAGES) {
      const signed = await d.signer.sign(digestRef(input.registry, name, manifest.data.images[name]));
      if (!signed.ok) return signed;
    }
    const signedBundle = await d.signer.sign(digestRef(input.registry, BUNDLE_IMAGE, bundle.value));
    if (!signedBundle.ok) return signedBundle;
    return ok({ manifest: manifest.data, bundleDigest: bundle.value });
  }
}
```

- [ ] **Step 4: Run it and see it pass**

Run: `pnpm --filter @jeeta/ops exec jest --config jest.config.cjs src/application/release.use-case.spec.ts && pnpm typecheck && pnpm lint`
Expected: `Tests: 2 passed, 2 total`; type-check and lint silent.

- [ ] **Step 5: Commit**

```bash
cd ..
git add v2/deploy/ops/src/application/release.use-case.ts v2/deploy/ops/src/application/release.use-case.spec.ts
git commit -m "feat(v2-ops): release job that pushes every image, writes release.json, bundles it and signs every digest"
cd v2
```

---

### Task 10: The backup jobs — physical, logical with the secret package, off-site, erasure log

Spec T19 and §12.6 (hourly cluster-consistent physical backup with WAL, daily logical dump per database, restic off-site, retention 48/30/12, the secret package of §10.2 off-site with the backups), §10.2 ("Sır paketi … bir alıcıya (age) şifrelenir ve yedekle birlikte dışarıda saklanır"), §10.4 (the erasure-log file shipped on every change to a separate path, never expiring), §9.7 (staged files written to a temporary place and deleted after the off-site copy; ≥ 95 % the writer stops); contracts §9.4 (status file at the start and at the end) with R6, R7. Each job is one method of `BackupUseCases`; each writes `startedStatus` before it does anything and `finishedStatus` after, also when it throws (`UNEXPECTED`). A restic step that fails because `/etc/jeeta/backup/backup.env` is missing reports `NOT_CONFIGURED` (the code the runbook explains), any other restic failure `RESTIC_FAILED`. `state.json` has a second writer — `update.sh` promotes releases while an off-site run may be pruning for minutes — so the prune time is written onto the state as it is at that moment, never onto the copy read before restic ran.

**Files:**
- Create: `v2/deploy/ops/src/application/backup.use-case.ts`
- Test: `v2/deploy/ops/src/application/backup.use-case.spec.ts`

**Interfaces:**
- Consumes: plan 07 — `ErasureFileRecordSchema` (`@jeeta/contracts`, the line format of `CONV_ERASURE_LOG_FILE`); Tasks 3, 4, 7 — `SECRET_PACKAGE_PATHS`, `BACKUP_TAGS`, `DATA_RETENTION`, `OFFSITE_MAX_AGE_MS`, `refuseWrite`, `SECRETS_RETENTION`, `shouldPrune`, `SNAPSHOT_FILES`, `stagedPath`, `stagedStamps`, `stamp`, `stampToResticTime`, `StagedKind`, `finishedStatus`, `startedStatus`, `HostJobErrorCode`, `JobOutcome`, the ports `ClusterDb`, `FileSystem`, `HostJobStore`, `Logger`, `ReleaseStore`, `Restic`, `SecretPackager`.
- Produces: `interface BackupPaths { staging: string; erasureLog: string }`, `interface BackupDeps { db; files; restic; packager; jobs; releases; clock; logger; paths; ageRecipient: string | null }`, `class BackupUseCases { physical(); logical(); offsite(); erasureLogShip() }` — each `Promise<JobOutcome>` and each writes its host-job status file (`backup-physical`, `backup-logical`, `backup-offsite`, `erasure-log-ship`).

- [ ] **Step 1: Write the failing test**

`v2/deploy/ops/src/application/backup.use-case.spec.ts` (the erasure record is synthetic: fixed UUIDv7s, an HMAC of `a`s):

```ts
import { err, FakeClock } from '@jeeta/kernel';
import { BackupUseCases } from './backup.use-case';
import { opsError, type Restic } from './ports';
import { FakeMachine, silentLogger } from '../../test/unit/fake-machine';

const STAGING = '/var/lib/jeeta/backup/staging';
const LOG = '/var/lib/jeeta/conversation/erasure-log.jsonl';
const RECIPIENT = 'age1' + 'q'.repeat(58);
const ERASED = JSON.stringify({
  v: 1, erasureId: '01900000-0000-7000-8000-0000000000e1', tenantId: '01900000-0000-7000-8000-000000000001',
  channelAccountId: '01900000-0000-7000-8000-0000000000a1', contactId: '01900000-0000-7000-8000-0000000000c1', mergedContactIds: [],
  conversationIds: ['01900000-0000-7000-8000-0000000000b1'], channel: 'EMAIL', addressKind: 'EMAIL', addressHmac: 'a'.repeat(64),
  requestedAt: '2026-10-02T10:00:00.000Z',
});

function setup(now = '2026-10-03T04:05:00.000Z') {
  const clock = new FakeClock(now);
  const fm = new FakeMachine(clock);
  for (const db of ['v2_auth', 'v2_mail', 'v2_conversation', 'v2_agent', 'v2_monitor']) fm.migrations.set(db, []);
  const uc = new BackupUseCases({
    db: fm, files: fm, restic: fm, packager: fm, jobs: fm, releases: fm.asReleases(), clock, logger: silentLogger,
    paths: { staging: STAGING, erasureLog: LOG }, ageRecipient: RECIPIENT,
  });
  return { fm, clock, uc };
}

describe('backup jobs (spec §12.6, §9.7, §10.4; contracts §9.4)', () => {
  it('physical: pg_basebackup into a .partial file, renamed when complete, status file with the size', async () => {
    const { fm, uc } = setup();
    expect(await uc.physical()).toEqual({ ok: true, counts: { bytes: 4096 } });
    expect(fm.calls).toContain(`db.basebackup ${STAGING}/physical/20261003T040500Z.tar.partial`);
    expect(fm.calls).toContain(`fs.rename ${STAGING}/physical/20261003T040500Z.tar.partial ${STAGING}/physical/20261003T040500Z.tar`);
    expect(fm.jobsByName.get('backup-physical')).toMatchObject({ lastOkAt: '2026-10-03T04:05:00.000Z', lastErrorCode: null, counts: { bytes: 4096 } });
  });
  it('physical refuses at 95 % disk use and leaves no file; a failed basebackup leaves no partial file', async () => {
    const full = setup();
    full.fm.disk = { usedPct: 95, freeBytes: 10 ** 12 };
    expect(await full.uc.physical()).toEqual({ ok: false, code: 'DISK_CRITICAL' });
    expect(full.fm.calls.some((c) => c.startsWith('db.basebackup'))).toBe(false);
    expect(full.fm.jobsByName.get('backup-physical')).toMatchObject({ lastErrorCode: 'DISK_CRITICAL' });
    const broken = setup();
    broken.fm.fail(`db.basebackup ${STAGING}/physical/20261003T040500Z.tar.partial`);
    expect(await broken.uc.physical()).toEqual({ ok: false, code: 'PG_BASEBACKUP_FAILED' });
    expect(broken.fm.calls).toContain(`fs.remove ${STAGING}/physical/20261003T040500Z.tar.partial`);
  });
  it('logical: one dump per v2 database, one tar, then the age-encrypted secret package', async () => {
    const { fm, uc } = setup();
    expect(await uc.logical()).toEqual({ ok: true, counts: { databases: 5, bytes: 5 * 1024, secretsBytes: 512 } });
    expect(fm.calls.filter((c) => c.startsWith('db.dump'))).toEqual(['db.dump v2_agent', 'db.dump v2_auth', 'db.dump v2_conversation', 'db.dump v2_mail', 'db.dump v2_monitor']);
    expect(fm.calls).toContain(`pack /etc/jeeta,/var/lib/jeeta-phone/home/.android age1qqqq ${STAGING}/secrets/20261003T040500Z.tar.age.partial`);
  });
  it('logical without an age recipient keeps the dumps and reports NOT_CONFIGURED', async () => {
    const { fm, clock } = setup();
    const uc = new BackupUseCases({ db: fm, files: fm, restic: fm, packager: fm, jobs: fm, releases: fm.asReleases(), clock, logger: silentLogger, paths: { staging: STAGING, erasureLog: LOG }, ageRecipient: null });
    expect(await uc.logical()).toMatchObject({ ok: false, code: 'NOT_CONFIGURED', counts: { databases: 5 } });
    expect(fm.calls.some((c) => c.startsWith(`fs.rename ${STAGING}/logical/`))).toBe(true);
  });
  it('offsite: uploads oldest first, deletes what it uploaded, applies retention, prunes once a day', async () => {
    const { fm, uc } = setup('2026-10-03T04:20:00.000Z');
    for (const f of ['physical/20261003T040500Z.tar', 'physical/20261003T030500Z.tar', 'logical/20261003T023500Z.tar', 'secrets/20261003T023500Z.tar.age']) {
      fm.files.set(`${STAGING}/${f}`, { content: 'x', facts: { uid: 0, gid: 0, mode: 0o100600, parentMode: 0o40700 } });
      fm.sizes.set(`${STAGING}/${f}`, 100);
    }
    expect(await uc.offsite()).toEqual({ ok: true, counts: { uploaded: 4, bytes: 400 } });
    expect(fm.calls.filter((c) => c.startsWith('restic.'))).toEqual([
      `restic.backup data jeeta-physical ${STAGING}/physical/20261003T030500Z.tar`,
      `restic.backup data jeeta-physical ${STAGING}/physical/20261003T040500Z.tar`,
      `restic.backup data jeeta-logical ${STAGING}/logical/20261003T023500Z.tar`,
      `restic.backup data jeeta-secrets ${STAGING}/secrets/20261003T023500Z.tar.age`,
      'restic.forget data jeeta-physical --keep-hourly 48 --keep-daily 30 --keep-monthly 12',
      'restic.forget data jeeta-logical --keep-hourly 48 --keep-daily 30 --keep-monthly 12',
      'restic.forget data jeeta-secrets --keep-last 10 --keep-monthly 12 --prune',
      'restic.latest data jeeta-physical',
    ]);
    expect([...fm.files.keys()].filter((k) => k.startsWith(STAGING))).toEqual([]);
    expect(fm.state.lastPruneAt).toBe('2026-10-03T04:20:00.000Z');
    fm.calls = [];
    await uc.offsite();
    expect(fm.calls).toContain('restic.forget data jeeta-secrets --keep-last 10 --keep-monthly 12');
  });
  it('offsite keeps a file whose upload failed and fails when the newest off-site physical snapshot is stale', async () => {
    const { fm, uc } = setup('2026-10-03T09:00:00.000Z');
    fm.files.set(`${STAGING}/physical/20261003T040500Z.tar`, { content: 'x', facts: { uid: 0, gid: 0, mode: 0o100600, parentMode: 0o40700 } });
    fm.fail(`restic.backup data jeeta-physical ${STAGING}/physical/20261003T040500Z.tar`);
    expect(await uc.offsite()).toMatchObject({ ok: false, code: 'RESTIC_FAILED' });
    expect(fm.files.has(`${STAGING}/physical/20261003T040500Z.tar`)).toBe(true);
    fm.failing.clear();
    fm.files.delete(`${STAGING}/physical/20261003T040500Z.tar`);
    fm.resticSnapshots.push({ id: 'old', time: '2026-10-03T06:00:00.000Z', repo: 'data', tag: 'jeeta-physical', file: 'physical.tar' });
    expect(await uc.offsite()).toMatchObject({ ok: false, code: 'OFFSITE_STALE' });
  });
  it('erasure-log-ship: the file to its own repository; an unreadable line is reported after the upload', async () => {
    const { fm, uc } = setup();
    expect(await uc.erasureLogShip()).toEqual({ ok: true, counts: { records: 0 } });
    fm.files.set(LOG, { content: `${ERASED}\n`, facts: { uid: 10140, gid: 10140, mode: 0o100600, parentMode: 0o40700 } });
    expect(await uc.erasureLogShip()).toEqual({ ok: true, counts: { records: 1 } });
    expect(fm.calls).toContain(`restic.backup erasure jeeta-erasure-log ${LOG}`);
    fm.files.set(LOG, { content: `${ERASED}\nnot json\n`, facts: { uid: 10140, gid: 10140, mode: 0o100600, parentMode: 0o40700 } });
    expect(await uc.erasureLogShip()).toEqual({ ok: false, code: 'ERASURE_LOG_UNREADABLE', counts: { records: 2, invalid: 1 } });
    expect(fm.calls.filter((c) => c.startsWith('restic.backup erasure'))).toHaveLength(2);
  });
  it('offsite records its prune on state.json as it is now, never on the copy it read before (update.sh is a second writer)', async () => {
    const { fm, clock } = setup('2026-10-03T04:20:00.000Z');
    const promoted = { v: 1 as const, current: { tag: 'jeeta2-0.2.0', bundleDigest: `sha256:${'b'.repeat(64)}`, installedAt: '2026-10-03T04:21:00.000Z', phoneRelease: null }, previous: null, lastPruneAt: null };
    const restic: Restic = {
      init: (r) => fm.init(r), backupFile: (r, f, o) => fm.backupFile(r, f, o), latest: (r, t) => fm.latest(r, t), dump: (r, i, f, t) => fm.dump(r, i, f, t),
      check: (r, s) => fm.check(r, s),
      forget: (r, t, p, prune) => { fm.state = promoted; return fm.forget(r, t, p, prune); },   // an update promotes while restic works
    };
    fm.resticSnapshots.push({ id: 'p1', time: '2026-10-03T04:05:00.000Z', repo: 'data', tag: 'jeeta-physical', file: 'physical.tar' });
    const uc = new BackupUseCases({ db: fm, files: fm, restic, packager: fm, jobs: fm, releases: fm.asReleases(), clock, logger: silentLogger, paths: { staging: STAGING, erasureLog: LOG }, ageRecipient: RECIPIENT });
    expect(await uc.offsite()).toEqual({ ok: true, counts: { uploaded: 0, bytes: 0 } });
    expect(fm.state).toEqual({ ...promoted, lastPruneAt: '2026-10-03T04:20:00.000Z' });
  });
  it('without backup.env the off-site jobs report NOT_CONFIGURED, not a restic failure', async () => {
    const { fm, clock } = setup();
    const missing = () => Promise.resolve(err(opsError('NOT_CONFIGURED', '/etc/jeeta/backup/backup.env is missing')));
    const restic: Restic = { init: missing, backupFile: missing, latest: missing, forget: missing, dump: missing, check: missing };
    const uc = new BackupUseCases({ db: fm, files: fm, restic, packager: fm, jobs: fm, releases: fm.asReleases(), clock, logger: silentLogger, paths: { staging: STAGING, erasureLog: LOG }, ageRecipient: RECIPIENT });
    expect(await uc.offsite()).toMatchObject({ ok: false, code: 'NOT_CONFIGURED' });
    fm.files.set(LOG, { content: `${ERASED}\n`, facts: { uid: 10140, gid: 10140, mode: 0o100600, parentMode: 0o40700 } });
    expect(await uc.erasureLogShip()).toMatchObject({ ok: false, code: 'NOT_CONFIGURED' });
    expect(fm.jobsByName.get('backup-offsite')).toMatchObject({ lastErrorCode: 'NOT_CONFIGURED' });
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run: `pnpm --filter @jeeta/ops exec jest --config jest.config.cjs src/application/backup.use-case.spec.ts`
Expected: FAIL — `Cannot find module './backup.use-case' from 'src/application/backup.use-case.spec.ts'`.

- [ ] **Step 3: Implement**

`v2/deploy/ops/src/application/backup.use-case.ts`:

```ts
// v2/deploy/ops/src/application/backup.use-case.ts — the host backup jobs (spec T19, §12.6, §10.4, §9.7; contracts §9.4):
// hourly cluster-consistent physical backup, daily logical dumps plus the age-encrypted secret package, the hourly
// off-site copy with retention, and the erasure log shipped on every change to its own repository. Each job writes its
// status file at the start and at the end; the monitor grades it (`monitor.host-job:<job>`).
import { ErasureFileRecordSchema, type HostJobName } from '@jeeta/contracts';
import type { Clock } from '@jeeta/kernel';
import {
  BACKUP_TAGS, DATA_RETENTION, OFFSITE_MAX_AGE_MS, refuseWrite, SECRETS_RETENTION, shouldPrune, SNAPSHOT_FILES, stagedPath,
  stagedStamps, stamp, stampToResticTime, type StagedKind,
} from '../domain/backup-rules';
import { finishedStatus, startedStatus, type HostJobErrorCode, type JobOutcome } from '../domain/host-job';
import { SECRET_PACKAGE_PATHS } from '../domain/secrets';
import type { ClusterDb, FileSystem, HostJobStore, Logger, OpsError, ReleaseStore, Restic, SecretPackager } from './ports';

export interface BackupPaths {
  /** /var/lib/jeeta/backup/staging (root, 0700). */
  staging: string;
  /** CONV_ERASURE_LOG_FILE on the host: /var/lib/jeeta/conversation/erasure-log.jsonl. */
  erasureLog: string;
}
export interface BackupDeps {
  db: ClusterDb; files: FileSystem; restic: Restic; packager: SecretPackager; jobs: HostJobStore; releases: ReleaseStore;
  clock: Clock; logger: Logger; paths: BackupPaths;
  /** The owner's offline age recipient (backup.env); null when backups are not configured. */
  ageRecipient: string | null;
}

const STAGED_KINDS: readonly StagedKind[] = ['physical', 'logical', 'secrets'];
const fail = (code: HostJobErrorCode, counts?: Record<string, number>): JobOutcome => (counts === undefined ? { ok: false, code } : { ok: false, code, counts });
/** A restic step failed: NOT_CONFIGURED when backup.env is missing (the CLI's stand-in restic says so), else RESTIC_FAILED. */
const resticFailure = (e: OpsError, counts?: Record<string, number>): JobOutcome => fail(e.code === 'NOT_CONFIGURED' ? 'NOT_CONFIGURED' : 'RESTIC_FAILED', counts);

export class BackupUseCases {
  constructor(private readonly d: BackupDeps) {}

  /** backup-physical (hourly): `pg_basebackup -Ft -X fetch` of the whole cluster into staging (spec §12.6 "küme düzeyinde tutarlı"). */
  physical(): Promise<JobOutcome> {
    return this.job('backup-physical', async () => {
      const { d } = this;
      if (!(await d.db.running())) return fail('PG_UNREACHABLE');
      const refused = await this.refused('backup-physical');
      if (refused !== null) return fail(refused);
      const target = stagedPath(d.paths.staging, 'physical', stamp(d.clock.wallNowIso()));
      await d.files.ensureDir(`${d.paths.staging}/physical`, { mode: 0o700, uid: 0, gid: 0 });
      const partial = `${target}.partial`;
      const r = await d.db.basebackup(partial);
      if (!r.ok) {
        await d.files.remove(partial);
        d.logger.error('pg_basebackup failed', { code: r.error.code });
        return fail('PG_BASEBACKUP_FAILED');
      }
      await d.files.rename(partial, target);
      return { ok: true, counts: { bytes: r.value } };
    });
  }

  /** backup-logical (daily): `pg_dump -Fc` of every v2 database, tarred, plus the secret package (spec §10.2). */
  logical(): Promise<JobOutcome> {
    return this.job('backup-logical', async () => {
      const { d } = this;
      if (!(await d.db.running())) return fail('PG_UNREACHABLE');
      const refused = await this.refused('backup-logical');
      if (refused !== null) return fail(refused);
      const s = stamp(d.clock.wallNowIso());
      const work = `${d.paths.staging}/logical/${s}.d`;
      await d.files.ensureDir(work, { mode: 0o700, uid: 0, gid: 0 });
      const databases = await d.db.databases();
      if (!databases.ok) { await d.files.remove(work); return fail('PG_DUMP_FAILED'); }
      let bytes = 0;
      for (const database of databases.value) {
        const dumped = await d.db.pgDump(database, `${work}/${database}.dump`);
        if (!dumped.ok) { await d.files.remove(work); return fail('PG_DUMP_FAILED'); }
        bytes += dumped.value;
      }
      const target = stagedPath(d.paths.staging, 'logical', s);
      const tarred = await d.packager.tarDir(work, `${target}.partial`);
      await d.files.remove(work);
      if (!tarred.ok) { await d.files.remove(`${target}.partial`); return fail('PG_DUMP_FAILED'); }
      await d.files.rename(`${target}.partial`, target);
      const counts = { databases: databases.value.length, bytes };
      if (d.ageRecipient === null) return fail('NOT_CONFIGURED', counts);
      await d.files.ensureDir(`${d.paths.staging}/secrets`, { mode: 0o700, uid: 0, gid: 0 });
      const secrets = stagedPath(d.paths.staging, 'secrets', s);
      const packed = await d.packager.pack(SECRET_PACKAGE_PATHS, d.ageRecipient, `${secrets}.partial`);
      if (!packed.ok) { await d.files.remove(`${secrets}.partial`); return fail('SECRETS_BUNDLE_FAILED', counts); }
      await d.files.rename(`${secrets}.partial`, secrets);
      return { ok: true, counts: { ...counts, secretsBytes: packed.value } };
    });
  }

  /** backup-offsite (hourly): every staged file to restic, oldest first, then deleted; retention; once a day a prune;
   *  and the newest off-site physical snapshot must be younger than OFFSITE_MAX_AGE_MS. */
  offsite(): Promise<JobOutcome> {
    return this.job('backup-offsite', async () => {
      const { d } = this;
      let uploaded = 0;
      let bytes = 0;
      for (const kind of STAGED_KINDS) {
        const stamps = stagedStamps(kind, await d.files.list(`${d.paths.staging}/${kind}`));
        for (const s of stamps) {
          const file = stagedPath(d.paths.staging, kind, s);
          const size = await d.files.sizeOf(file);
          const r = await d.restic.backupFile('data', file, { tag: BACKUP_TAGS[kind], stdinFilename: SNAPSHOT_FILES[kind], time: stampToResticTime(s) });
          if (!r.ok) return resticFailure(r.error, { uploaded, bytes });
          await d.files.remove(file);
          uploaded += 1;
          bytes += size;
        }
      }
      const state = await d.releases.readState();
      const nowIso = d.clock.wallNowIso();
      const prune = shouldPrune(state.lastPruneAt, nowIso);
      for (const [tag, policy, last] of [
        [BACKUP_TAGS.physical, DATA_RETENTION, false], [BACKUP_TAGS.logical, DATA_RETENTION, false], [BACKUP_TAGS.secrets, SECRETS_RETENTION, prune],
      ] as const) {
        const forgot = await d.restic.forget('data', tag, policy, last);
        if (!forgot.ok) return resticFailure(forgot.error, { uploaded, bytes });
      }
      // Read state.json again right before writing: update.sh may have promoted a release while restic worked (minutes),
      // and writing the copy read above would put the old release back as current.
      if (prune) await d.releases.writeState({ ...(await d.releases.readState()), lastPruneAt: nowIso });
      const newest = await d.restic.latest('data', BACKUP_TAGS.physical);
      if (!newest.ok) return resticFailure(newest.error, { uploaded, bytes });
      if (newest.value === null || Date.parse(nowIso) - Date.parse(newest.value.time) > OFFSITE_MAX_AGE_MS) return fail('OFFSITE_STALE', { uploaded, bytes });
      return { ok: true, counts: { uploaded, bytes } };
    });
  }

  /** erasure-log-ship (on every change, spec §10.4): the erasure log to its own, never-pruned repository. */
  erasureLogShip(): Promise<JobOutcome> {
    return this.job('erasure-log-ship', async () => {
      const { d } = this;
      const text = await d.files.readText(d.paths.erasureLog);
      if (text === null) return { ok: true, counts: { records: 0 } };
      const shipped = await d.restic.backupFile('erasure', d.paths.erasureLog, {
        tag: BACKUP_TAGS.erasureLog, stdinFilename: SNAPSHOT_FILES.erasureLog, time: stampToResticTime(stamp(d.clock.wallNowIso())),
      });
      const lines = text.split('\n').filter((l) => l.trim() !== '');
      const invalid = lines.filter((l) => {
        try { return !ErasureFileRecordSchema.safeParse(JSON.parse(l)).success; } catch { return true; }
      }).length;
      if (!shipped.ok) return resticFailure(shipped.error, { records: lines.length });
      if (invalid > 0) return fail('ERASURE_LOG_UNREADABLE', { records: lines.length, invalid });
      return { ok: true, counts: { records: lines.length } };
    });
  }

  /** Why a writer must not start (spec §9.7 ≥ 95 %; the staging budget; the last run's size must fit). */
  private async refused(job: HostJobName): Promise<HostJobErrorCode | null> {
    const { d } = this;
    const disk = await d.files.diskUsage(d.paths.staging);
    const staged = await d.files.sizeOf(d.paths.staging);
    const last = (await d.jobs.read(job))?.counts['bytes'] ?? 0;
    return refuseWrite(disk, last, staged);
  }

  private async job(job: HostJobName, run: () => Promise<JobOutcome>): Promise<JobOutcome> {
    const { d } = this;
    await d.jobs.write(startedStatus(await d.jobs.read(job), job, d.clock.wallNowIso()));
    let outcome: JobOutcome;
    try {
      outcome = await run();
    } catch (e) {
      d.logger.error('host job threw', { job, error: e instanceof Error ? e.message : 'unknown' });
      outcome = { ok: false, code: 'UNEXPECTED' };
    }
    await d.jobs.write(finishedStatus(await d.jobs.read(job), job, d.clock.wallNowIso(), outcome));
    return outcome;
  }
}
```

- [ ] **Step 4: Run it and see it pass**

Run: `pnpm --filter @jeeta/ops exec jest --config jest.config.cjs src/application/backup.use-case.spec.ts && pnpm typecheck && pnpm lint`
Expected: `Tests: 9 passed, 9 total`; type-check and lint silent.

- [ ] **Step 5: Commit**

```bash
cd ..
git add v2/deploy/ops/src/application/backup.use-case.ts v2/deploy/ops/src/application/backup.use-case.spec.ts
git commit -m "feat(v2-ops): physical, logical and off-site backups, the age-encrypted secret package and the erasure-log copy"
cd v2
```

---

### Task 11: The monthly restore drill and a real restore in the spec's order

Spec §12.6 ("Aylık otomatik geri yükleme tatbikatı (aynı makinede boş bir Postgres'e)"; the restore order (1)–(5); "Sınanmamış yedek, yedek değildir"), §10.4 ("Geri yüklemeden sonra konuşma servisi dosyadaki her kaydı yeniden uygular"), §7.3 AI mode `RESTORE_HOLD`; contracts D175 (the restore-hold CLI `node dist/composition/cli.js restore-hold --reason <text>` of the conversation image, which works without NATS — plan 07 Task 14), D172. The drill restores the newest **off-site** physical snapshot into a throw-away PostgreSQL on an internal Docker network, checks that every database is there with its migration history and that every table reads, runs the restore-hold step of the active release's conversation image against the restored database only (the URL is rebuilt for the drill host; NATS is unreachable; the seed and key ring are throw-away), checks `aiMode = RESTORE_HOLD`, counts the erasure-log records a real restore would re-apply, checks 5 % of the repository's data, and always cleans up. A real restore asks for the active tag as confirmation, keeps the current data directory aside, and holds the AI before any service starts.

**Files:**
- Create: `v2/deploy/ops/src/application/drill.use-case.ts`, `v2/deploy/ops/src/application/restore.use-case.ts`
- Test: `v2/deploy/ops/src/application/drill-restore.use-case.spec.ts`

**Interfaces:**
- Consumes: plan 01a — `DEFAULT_TENANT_ID`, `ErasureFileRecordSchema`; Tasks 1, 3, 4, 7 — `digestRef`, `APP_RESTART_ORDER`, `MIGRATE_STEP`, `MIGRATION_ORDER`, `passwordOfUrl`, `BACKUP_TAGS`, `DISK_REFUSE_PCT`, `DRILL_FREE_EXTRA_BYTES`, `DRILL_FREE_FACTOR`, `SNAPSHOT_FILES`, `stamp`, `finishedStatus`, `startedStatus`, the ports.
- Produces (`drill.use-case.ts`): `DRILL_REQUIRED_DATABASES`, `interface DrillDeps { restic; sandbox; files; jobs; releases; clock; logger; paths: { work; conversationDatabaseUrl; erasureLog } }`, `class DrillUseCase { execute(): Promise<JobOutcome> }` (status file `restore-drill`; counts `databases`, `tables`, `rows`, `restoreMs`, `snapshotAgeMs`, `erasureToReapply`).
- Produces (`restore.use-case.ts`): `interface RestoreDeps { restic; compose; pgData; phone; files; releases; clock; logger; paths: { work; preRestore; erasureLog }; conversationUid: number }`, `interface RestoreInput { snapshot: string; confirm: string }`, `interface RestoreReport { snapshot; savedTo; erasureLogRestored; next: string[] }`, `class RestoreUseCase { execute(input): Promise<OpsResult<RestoreReport>> }` (codes `NOT_INSTALLED`, `CONFIRMATION_MISMATCH`, `DRILL_NO_SNAPSHOT`, `RESTORE_HOLD_FAILED`, the adapters' codes).

- [ ] **Step 1: Write the failing test**

`v2/deploy/ops/src/application/drill-restore.use-case.spec.ts`:

```ts
import { FakeClock } from '@jeeta/kernel';
import { databaseUrl } from '../domain/secrets';
import { DrillUseCase } from './drill.use-case';
import { RestoreUseCase } from './restore.use-case';
import { FakeMachine, silentLogger } from '../../test/unit/fake-machine';
import { d, sampleManifest } from '../../test/unit/fixtures';

const WORK = '/var/lib/jeeta/backup/drill';
const LOG = '/var/lib/jeeta/conversation/erasure-log.jsonl';
const URL_FILE = '/etc/jeeta/secrets/conversation/database_url';
const TAG = 'jeeta2-0.2.0';
const id = (n: number): string => `01900000-0000-7000-8000-0000000000${String(n).padStart(2, '0')}`;
const record = (n: number): string => JSON.stringify({
  v: 1, erasureId: id(n), tenantId: '01900000-0000-7000-8000-000000000001', channelAccountId: id(90), contactId: id(91), mergedContactIds: [],
  conversationIds: [id(92)], channel: 'EMAIL', addressKind: 'EMAIL', addressHmac: 'b'.repeat(64), requestedAt: '2026-10-01T10:00:00.000Z',
});

function setup() {
  const clock = new FakeClock('2026-10-03T04:30:00.000Z');
  const fm = new FakeMachine(clock);
  fm.state = { v: 1, current: { tag: TAG, bundleDigest: d('f'), installedAt: '2026-10-01T00:00:00.000Z', phoneRelease: null }, previous: null, lastPruneAt: null };
  fm.manifests.set(TAG, sampleManifest({ tag: TAG }, 'a'));
  fm.files.set(URL_FILE, { content: databaseUrl('conversation', 'cd'.repeat(24), 'compose'), facts: { uid: 10140, gid: 10140, mode: 0o100400, parentMode: 0o40700 } });
  fm.files.set(LOG, { content: `${record(1)}\n${record(2)}\n`, facts: { uid: 10140, gid: 10140, mode: 0o100600, parentMode: 0o40700 } });
  fm.resticSnapshots.push({ id: 'snap1234567890ab', time: '2026-10-03T04:05:00Z', repo: 'data', tag: 'jeeta-physical', file: 'physical.tar' });
  fm.queries.set('FROM pg_database', 'v2_agent\nv2_auth\nv2_conversation\nv2_mail\nv2_monitor');
  fm.queries.set('_prisma_migrations', '3');
  fm.queries.set('string_agg', 'SELECT 0 AS c');
  fm.queries.set("count(*) FROM pg_tables", '4');
  fm.queries.set('sum(c)', '10');
  fm.queries.set('"aiMode"', 'RESTORE_HOLD');
  fm.queries.set('FROM erasure_log', id(1));
  return { fm, clock };
}

describe('monthly restore drill (spec §12.6)', () => {
  it('restores the newest off-site snapshot, reads every database, holds the AI, counts what the erasure log re-applies', async () => {
    const { fm, clock } = setup();
    const uc = new DrillUseCase({ restic: fm, sandbox: fm.asDrill(), files: fm, jobs: fm, releases: fm.asReleases(), clock, logger: silentLogger, paths: { work: WORK, conversationDatabaseUrl: URL_FILE, erasureLog: LOG } });
    const r = await uc.execute();
    expect(r).toEqual({ ok: true, counts: { databases: 5, tables: 20, rows: 50, restoreMs: 0, snapshotAgeMs: 25 * 60_000, erasureToReapply: 1 } });
    const c = fm.calls;
    expect(c.indexOf('restic.latest data jeeta-physical')).toBeLessThan(c.indexOf(`restic.dump data snap1234567890ab /physical.tar ${WORK}/physical.tar`));
    expect(c.indexOf(`drill.restore ${WORK}/physical.tar`)).toBeLessThan(c.indexOf('drill.start'));
    expect(c).toContain(`drill.restoreHold ghcr.io/acme/jeeta-v2-conversation@${d('a')} jeeta-v2-drill-pg restore drill snap12345678`);
    expect(c[c.length - 2]).toBe('drill.cleanup');
    expect(fm.jobsByName.get('restore-drill')).toMatchObject({ lastErrorCode: null, counts: { erasureToReapply: 1 } });
  });
  it('fails when a database is missing, when the AI is not held, and with no snapshot — always cleaning up', async () => {
    const missing = setup();
    missing.fm.queries.set('FROM pg_database', 'v2_auth\nv2_mail');
    const uc1 = new DrillUseCase({ restic: missing.fm, sandbox: missing.fm.asDrill(), files: missing.fm, jobs: missing.fm, releases: missing.fm.asReleases(), clock: missing.clock, logger: silentLogger, paths: { work: WORK, conversationDatabaseUrl: URL_FILE, erasureLog: LOG } });
    expect(await uc1.execute()).toMatchObject({ ok: false, code: 'DRILL_VERIFY_FAILED' });
    expect(missing.fm.calls.filter((x) => x === 'drill.cleanup')).toHaveLength(2);
    const notHeld = setup();
    notHeld.fm.queries.set('"aiMode"', 'ON');
    const uc2 = new DrillUseCase({ restic: notHeld.fm, sandbox: notHeld.fm.asDrill(), files: notHeld.fm, jobs: notHeld.fm, releases: notHeld.fm.asReleases(), clock: notHeld.clock, logger: silentLogger, paths: { work: WORK, conversationDatabaseUrl: URL_FILE, erasureLog: LOG } });
    expect(await uc2.execute()).toMatchObject({ ok: false, code: 'DRILL_RESTORE_HOLD_FAILED' });
    const none = setup();
    none.fm.resticSnapshots = [];
    const uc3 = new DrillUseCase({ restic: none.fm, sandbox: none.fm.asDrill(), files: none.fm, jobs: none.fm, releases: none.fm.asReleases(), clock: none.clock, logger: silentLogger, paths: { work: WORK, conversationDatabaseUrl: URL_FILE, erasureLog: LOG } });
    expect(await uc3.execute()).toEqual({ ok: false, code: 'DRILL_NO_SNAPSHOT', counts: {} });
    // spec §12.6 "altı veritabanı": on a machine with the phone host stack, a snapshot without v2_phone is incomplete
    const phone = setup();
    phone.fm.state = { ...phone.fm.state, current: { tag: TAG, bundleDigest: d('f'), installedAt: '2026-10-01T00:00:00.000Z', phoneRelease: TAG } };
    const uc4 = new DrillUseCase({ restic: phone.fm, sandbox: phone.fm.asDrill(), files: phone.fm, jobs: phone.fm, releases: phone.fm.asReleases(), clock: phone.clock, logger: silentLogger, paths: { work: WORK, conversationDatabaseUrl: URL_FILE, erasureLog: LOG } });
    expect(await uc4.execute()).toMatchObject({ ok: false, code: 'DRILL_VERIFY_FAILED', counts: { databases: 5 } });
    expect(phone.fm.calls.filter((x) => x === 'drill.cleanup')).toHaveLength(2);
  });
});

describe('restore from backup (spec §12.6 order)', () => {
  const restore = (fm: FakeMachine, clock: FakeClock) => new RestoreUseCase({
    restic: fm, compose: fm.asCompose(), pgData: fm.asPgData(), phone: fm.asPhone(), files: fm, releases: fm.asReleases(), clock, logger: silentLogger,
    paths: { work: WORK, preRestore: '/var/lib/jeeta/backup/pre-restore', erasureLog: LOG }, conversationUid: 10140,
  });
  it('refuses without the typed confirmation', async () => {
    const { fm, clock } = setup();
    expect(await restore(fm, clock).execute({ snapshot: 'latest', confirm: 'yes' })).toMatchObject({ ok: false, error: { code: 'CONFIRMATION_MISMATCH' } });
    expect(fm.calls).toEqual([]);
  });
  it('holds the AI before any service starts and brings the erasure log back first on a lost machine', async () => {
    const { fm, clock } = setup();
    fm.files.delete(LOG);
    fm.resticSnapshots.push({ id: 'er1', time: '2026-10-03T04:00:00Z', repo: 'erasure', tag: 'jeeta-erasure-log', file: 'erasure-log.jsonl' });
    const r = await restore(fm, clock).execute({ snapshot: 'latest', confirm: TAG });
    expect(r).toMatchObject({ ok: true, value: { snapshot: 'snap1234567890ab', erasureLogRestored: true } });
    const c = fm.calls;
    const hold = c.indexOf(`compose.run ${TAG} conversation node dist/composition/cli.js restore-hold --reason restore snap12345678`);
    expect(c.indexOf(`compose.stop ${TAG} monitor,auth,mail,conversation,agent,gateway,cloudflared,postgres`)).toBeLessThan(c.indexOf('pgdata.saveAndWipe /var/lib/jeeta/backup/pre-restore/20261003T043000Z.tar'));
    expect(c.indexOf(`pgdata.restore ${WORK}/physical.tar`)).toBeLessThan(c.indexOf(`compose.up ${TAG} postgres --wait`));
    expect(c.indexOf(`compose.runOnce ${TAG} conversation-migrate`)).toBeLessThan(hold);
    expect(hold).toBeLessThan(c.indexOf(`restic.dump erasure er1 /erasure-log.jsonl ${LOG}`));
    expect(c.indexOf(`fs.write ${LOG} 600 10140`)).toBeLessThan(c.indexOf(`compose.up ${TAG} monitor,auth,mail,conversation,agent,gateway`));
    expect(hold).toBeLessThan(c.indexOf(`compose.up ${TAG} nats --wait`));
  });
  it('with the phone host stack: stops the phone first, migrates it before the hold, starts it after the containers', async () => {
    const { fm, clock } = setup();
    fm.state = { ...fm.state, current: { tag: TAG, bundleDigest: d('f'), installedAt: '2026-10-01T00:00:00.000Z', phoneRelease: TAG } };
    expect((await restore(fm, clock).execute({ snapshot: 'latest', confirm: TAG })).ok).toBe(true);
    const c = fm.calls;
    const hold = c.indexOf(`compose.run ${TAG} conversation node dist/composition/cli.js restore-hold --reason restore snap12345678`);
    expect(c.indexOf('phone.stop')).toBeLessThan(c.indexOf(`compose.stop ${TAG} monitor,auth,mail,conversation,agent,gateway,cloudflared,postgres`));
    expect(c.indexOf(`phone.migrate ${TAG} up`)).toBeLessThan(hold);
    expect(c.indexOf(`compose.up ${TAG} cloudflared`)).toBeLessThan(c.indexOf(`phone.activate ${TAG}`));
  });
  it('a failed restore-hold starts nothing', async () => {
    const { fm, clock } = setup();
    fm.fail(`compose.run ${TAG} conversation node dist/composition/cli.js restore-hold --reason restore snap12345678`);
    expect(await restore(fm, clock).execute({ snapshot: 'latest', confirm: TAG })).toMatchObject({ ok: false, error: { code: 'RESTORE_HOLD_FAILED' } });
    expect(fm.calls.some((c) => c.startsWith(`compose.up ${TAG} monitor`) || c.startsWith(`compose.up ${TAG} nats`))).toBe(false);
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run: `pnpm --filter @jeeta/ops exec jest --config jest.config.cjs src/application/drill-restore.use-case.spec.ts`
Expected: FAIL — `Cannot find module './drill.use-case' from 'src/application/drill-restore.use-case.spec.ts'`.

- [ ] **Step 3: Implement**

`v2/deploy/ops/src/application/drill.use-case.ts`:

```ts
// v2/deploy/ops/src/application/drill.use-case.ts — the monthly automatic restore drill (spec §12.6 "Aylık otomatik geri
// yükleme tatbikatı (aynı makinede boş bir Postgres'e)", T19 "Sınanmamış yedek, yedek değildir"): the newest OFF-SITE
// physical snapshot into a throw-away PostgreSQL on an internal network, every v2 database read end to end, the
// conversation's restore-hold step run against it (spec §12.6 step 2) with no way to reach production, and the erasure
// log compared with the restored erasure_log (what a real restore would re-apply, spec §10.4).
import { DEFAULT_TENANT_ID, ErasureFileRecordSchema } from '@jeeta/contracts';
import type { Clock } from '@jeeta/kernel';
import { BACKUP_TAGS, DISK_REFUSE_PCT, DRILL_FREE_EXTRA_BYTES, DRILL_FREE_FACTOR, SNAPSHOT_FILES } from '../domain/backup-rules';
import { finishedStatus, startedStatus, type HostJobErrorCode, type JobOutcome } from '../domain/host-job';
import { digestRef } from '../domain/release';
import { passwordOfUrl } from '../domain/secrets';
import type { DrillSandbox, FileSystem, HostJobStore, Logger, ReleaseStore, Restic } from './ports';

/** The databases every restore must contain; `v2_phone` too when the active release runs the phone host stack (spec
 *  §11.1, §12.6 "altı veritabanı"). */
export const DRILL_REQUIRED_DATABASES = ['v2_auth', 'v2_mail', 'v2_conversation', 'v2_agent', 'v2_monitor'] as const;

export interface DrillDeps {
  restic: Restic; sandbox: DrillSandbox; files: FileSystem; jobs: HostJobStore; releases: ReleaseStore; clock: Clock; logger: Logger;
  paths: { work: string; conversationDatabaseUrl: string; erasureLog: string };
}

const fail = (code: HostJobErrorCode, counts: Record<string, number> = {}): JobOutcome => ({ ok: false, code, counts });
const lines = (text: string): string[] => text.split('\n').map((l) => l.trim()).filter((l) => l !== '');

export class DrillUseCase {
  constructor(private readonly d: DrillDeps) {}

  async execute(): Promise<JobOutcome> {
    const { d } = this;
    await d.jobs.write(startedStatus(await d.jobs.read('restore-drill'), 'restore-drill', d.clock.wallNowIso()));
    let outcome: JobOutcome;
    try {
      outcome = await this.run();
    } catch (e) {
      d.logger.error('restore drill threw', { error: e instanceof Error ? e.message : 'unknown' });
      outcome = { ok: false, code: 'UNEXPECTED' };
    } finally {
      await d.sandbox.cleanup();
      await d.files.remove(`${d.paths.work}/${SNAPSHOT_FILES.physical}`);
    }
    await d.jobs.write(finishedStatus(await d.jobs.read('restore-drill'), 'restore-drill', d.clock.wallNowIso(), outcome));
    return outcome;
  }

  private async run(): Promise<JobOutcome> {
    const { d } = this;
    const state = await d.releases.readState();
    if (state.current === null) return fail('NOT_CONFIGURED');
    const manifest = await d.releases.readManifest(state.current.tag);
    if (!manifest.ok) return fail('NOT_CONFIGURED');
    const snap = await d.restic.latest('data', BACKUP_TAGS.physical);
    if (!snap.ok) return fail(snap.error.code === 'NOT_CONFIGURED' ? 'NOT_CONFIGURED' : 'RESTIC_FAILED');
    if (snap.value === null) return fail('DRILL_NO_SNAPSHOT');
    const required: readonly string[] = state.current.phoneRelease === null ? DRILL_REQUIRED_DATABASES : [...DRILL_REQUIRED_DATABASES, 'v2_phone'];
    const disk = await d.files.diskUsage(d.paths.work);
    const lastBytes = (await d.jobs.read('backup-physical'))?.counts['bytes'] ?? 0;
    if (disk.usedPct >= DISK_REFUSE_PCT) return fail('DISK_CRITICAL');
    if (disk.freeBytes < lastBytes * DRILL_FREE_FACTOR + DRILL_FREE_EXTRA_BYTES) return fail('DISK_LOW');

    const t0 = d.clock.monotonicMs();
    await d.sandbox.cleanup();
    await d.files.ensureDir(d.paths.work, { mode: 0o700, uid: 0, gid: 0 });
    const tar = `${d.paths.work}/${SNAPSHOT_FILES.physical}`;
    const dumped = await d.restic.dump('data', snap.value.id, `/${SNAPSHOT_FILES.physical}`, tar);
    if (!dumped.ok) return fail('RESTIC_FAILED');
    const restored = await d.sandbox.restore(tar);
    await d.files.remove(tar);
    if (!restored.ok) return fail('DRILL_RESTORE_FAILED');
    const started = await d.sandbox.start();
    if (!started.ok) return fail('DRILL_RESTORE_FAILED');
    const restoreMs = Math.round(d.clock.monotonicMs() - t0);

    // Every database is there, has its migration history, and every table reads end to end.
    const dbs = await d.sandbox.query('postgres', "SELECT datname FROM pg_database WHERE datname LIKE 'v2\\_%' ORDER BY 1");
    if (!dbs.ok) return fail('DRILL_VERIFY_FAILED');
    const present = lines(dbs.value);
    if (required.some((db) => !present.includes(db))) return fail('DRILL_VERIFY_FAILED', { databases: present.length });
    let tables = 0;
    let rows = 0;
    for (const db of present) {
      const history = await d.sandbox.query(db, 'SELECT count(*) FROM _prisma_migrations WHERE finished_at IS NOT NULL AND rolled_back_at IS NULL');
      if (!history.ok || Number(history.value) < 1) return fail('DRILL_VERIFY_FAILED', { databases: present.length });
      const countSql = await d.sandbox.query(db,
        "SELECT coalesce(string_agg(format('SELECT count(*) AS c FROM %I.%I', schemaname, tablename), ' UNION ALL '), 'SELECT 0 AS c') FROM pg_tables WHERE schemaname = 'public'");
      const tableCount = await d.sandbox.query(db, "SELECT count(*) FROM pg_tables WHERE schemaname = 'public'");
      if (!countSql.ok || !tableCount.ok) return fail('DRILL_VERIFY_FAILED', { databases: present.length });
      const rowCount = await d.sandbox.query(db, `SELECT coalesce(sum(c), 0) FROM (${countSql.value}) t`);
      if (!rowCount.ok) return fail('DRILL_VERIFY_FAILED', { databases: present.length });
      tables += Number(tableCount.value);
      rows += Number(rowCount.value);
    }

    // Spec §12.6 step 2 against the restored cluster only: the URL is rebuilt for the drill host, never the live one.
    const liveUrl = (await d.files.readText(d.paths.conversationDatabaseUrl))?.trim() ?? '';
    const password = passwordOfUrl('conversation', liveUrl);
    if (password === null) return fail('NOT_CONFIGURED');
    const drillUrl = `postgresql://v2_conversation:${password}@${d.sandbox.pgHost}:5432/v2_conversation`;
    const m = manifest.value;
    const held = await d.sandbox.runRestoreHold(digestRef(m.registry, 'conversation', m.images.conversation), drillUrl, `restore drill ${snap.value.id.slice(0, 12)}`);
    if (!held.ok) return fail('DRILL_RESTORE_HOLD_FAILED', { databases: present.length, tables, rows, restoreMs });
    const mode = await d.sandbox.query('v2_conversation', `SELECT "aiMode" FROM settings WHERE "tenantId" = '${DEFAULT_TENANT_ID}'`);
    if (!mode.ok || mode.value.trim() !== 'RESTORE_HOLD') return fail('DRILL_RESTORE_HOLD_FAILED', { databases: present.length, tables, rows, restoreMs });

    // What a real restore re-applies from the erasure log (spec §10.4 "Silme günlüğü yedekten bağımsızdır").
    const fileIds: string[] = [];
    for (const line of lines((await d.files.readText(d.paths.erasureLog)) ?? '')) {
      let parsed: unknown;
      try { parsed = JSON.parse(line); } catch { return fail('ERASURE_LOG_UNREADABLE'); }
      const record = ErasureFileRecordSchema.safeParse(parsed);
      if (!record.success) return fail('ERASURE_LOG_UNREADABLE');
      fileIds.push(record.data.erasureId);
    }
    const restoredIds = await d.sandbox.query('v2_conversation', 'SELECT id FROM erasure_log');
    if (!restoredIds.ok) return fail('DRILL_VERIFY_FAILED');
    const inTable = new Set(lines(restoredIds.value));
    const erasureToReapply = fileIds.filter((id) => !inTable.has(id)).length;

    const checked = await d.restic.check('data', '5%');
    if (!checked.ok) return fail('RESTIC_FAILED');
    const snapshotAgeMs = Math.max(0, Date.parse(d.clock.wallNowIso()) - Date.parse(snap.value.time));
    return { ok: true, counts: { databases: present.length, tables, rows, restoreMs, snapshotAgeMs, erasureToReapply } };
  }
}
```

`v2/deploy/ops/src/application/restore.use-case.ts`:

```ts
// v2/deploy/ops/src/application/restore.use-case.ts — a real restore from backup, in the order of spec §12.6: (1) the
// whole cluster from one consistent physical snapshot; (2) BEFORE any service starts, the AI mode becomes RESTORE_HOLD;
// (3) the services start and the usual mechanisms close the gap; (4) the erasure log is re-applied (the conversation
// service does it at start, plan 07); (5) the operator reviews "insan bekliyor" and enables the AI with step-up.
import { err, ok, type Clock } from '@jeeta/kernel';
import { BACKUP_TAGS, SNAPSHOT_FILES, stamp } from '../domain/backup-rules';
import { APP_RESTART_ORDER, MIGRATE_STEP, MIGRATION_ORDER } from '../domain/release';
import { opsError, type ComposeStack, type FileSystem, type Logger, type OpsResult, type PgDataVolume, type PhoneHost, type ReleaseStore, type Restic } from './ports';

export interface RestoreDeps {
  restic: Restic; compose: ComposeStack; pgData: PgDataVolume; phone: PhoneHost; files: FileSystem; releases: ReleaseStore; clock: Clock; logger: Logger;
  paths: { work: string; preRestore: string; erasureLog: string };
  /** uid of the conversation container (contracts §9.5: 10140), owner of the erasure log. */
  conversationUid: number;
}
/** `snapshot`: a restic snapshot id, or `latest` for the newest physical snapshot. */
export interface RestoreInput { snapshot: string; confirm: string }
export interface RestoreReport { snapshot: string; savedTo: string; erasureLogRestored: boolean; next: string[] }

export class RestoreUseCase {
  constructor(private readonly d: RestoreDeps) {}

  async execute(input: RestoreInput): Promise<OpsResult<RestoreReport>> {
    const { d } = this;
    const state = await d.releases.readState();
    if (state.current === null) return err(opsError('NOT_INSTALLED', 'nothing is installed: install the release first, then restore'));
    const tag = state.current.tag;
    if (input.confirm !== tag) return err(opsError('CONFIRMATION_MISMATCH', `type the active release tag after --confirm (${tag})`));
    let snapshotId = input.snapshot;
    if (snapshotId === 'latest') {
      const latest = await d.restic.latest('data', BACKUP_TAGS.physical);
      if (!latest.ok) return latest;
      if (latest.value === null) return err(opsError('DRILL_NO_SNAPSHOT', 'the off-site repository holds no physical snapshot'));
      snapshotId = latest.value.id;
    }
    const s = stamp(d.clock.wallNowIso());
    const tar = `${d.paths.work}/${SNAPSHOT_FILES.physical}`;
    await d.files.ensureDir(d.paths.work, { mode: 0o700, uid: 0, gid: 0 });
    const dumped = await d.restic.dump('data', snapshotId, `/${SNAPSHOT_FILES.physical}`, tar);
    if (!dumped.ok) return dumped;

    // (1) Nothing may send while the cluster is replaced.
    if (state.current.phoneRelease !== null) await d.phone.stop();
    const stopped = await d.compose.stop(tag, [...APP_RESTART_ORDER, 'cloudflared', 'postgres']);
    if (!stopped.ok) return stopped;
    await d.files.ensureDir(d.paths.preRestore, { mode: 0o700, uid: 0, gid: 0 });
    const savedTo = `${d.paths.preRestore}/${s}.tar`;
    const saved = await d.pgData.saveAndWipe(savedTo);
    if (!saved.ok) return saved;
    const restored = await d.pgData.restore(tar);
    await d.files.remove(tar);
    if (!restored.ok) return err(opsError(restored.error.code, `${restored.error.message}; the previous data is in ${savedTo}`));
    const pg = await d.compose.up(tag, ['postgres'], true);
    if (!pg.ok) return pg;
    // The snapshot may predate this release's migrations: the one-shot steps bring the schema forward (idempotent).
    for (const svc of MIGRATION_ORDER) {
      const step = MIGRATE_STEP[svc];
      if (step.kind !== 'compose') continue;
      const migrated = await d.compose.runOnce(tag, step.service);
      if (!migrated.ok) return migrated;
    }
    if (state.current.phoneRelease !== null) {
      const migrated = await d.phone.migrate(state.current.phoneRelease, { up: true });
      if (!migrated.ok) return migrated;
    }

    // (2) RESTORE_HOLD before any service starts; a failure here stops the restore with every sender down.
    const held = await d.compose.runCommand(tag, 'conversation', ['node', 'dist/composition/cli.js', 'restore-hold', '--reason', `restore ${snapshotId.slice(0, 12)}`]);
    if (!held.ok) return err(opsError('RESTORE_HOLD_FAILED', `${held.error.message}; nothing was started — run the restore-hold step by hand (runbook backup-and-restore.md)`));

    // (4) The erasure log must exist before the conversation starts; a lost machine gets it from its own repository.
    let erasureLogRestored = false;
    if ((await d.files.readText(d.paths.erasureLog)) === null) {
      const latest = await d.restic.latest('erasure', BACKUP_TAGS.erasureLog);
      if (latest.ok && latest.value !== null) {
        const got = await d.restic.dump('erasure', latest.value.id, `/${SNAPSHOT_FILES.erasureLog}`, d.paths.erasureLog);
        if (!got.ok) return got;
        const text = (await d.files.readText(d.paths.erasureLog)) ?? '';
        await d.files.writeAtomic(d.paths.erasureLog, text, { mode: 0o600, uid: d.conversationUid, gid: d.conversationUid });
        erasureLogRestored = true;
      }
    }

    // (3) Start everything; the services close the gap (mail re-reads from its cursor, phone re-observes, reconcilers).
    for (const step of [['nats'], [...APP_RESTART_ORDER], ['cloudflared']]) {
      const up = await d.compose.up(tag, step, step[0] === 'nats');
      if (!up.ok) return up;
    }
    if (state.current.phoneRelease !== null) {
      const phone = await d.phone.activate(state.current.phoneRelease);
      if (!phone.ok) return phone;
    }
    d.logger.info('restore done', { snapshot: snapshotId.slice(0, 12) });
    return ok({
      snapshot: snapshotId, savedTo, erasureLogRestored,
      next: [
        'Open the console: every turn that arrived since the snapshot waits with RESTORE_HOLD in "insan bekliyor".',
        'Answer or dismiss them, then enable the AI with step-up (Kurulum > AI kipi > AI\'ı aç).',
        `When the restored system is confirmed, delete ${savedTo}.`,
      ],
    });
  }
}
```

- [ ] **Step 4: Run it and see it pass**

Run: `pnpm --filter @jeeta/ops exec jest --config jest.config.cjs src/application/drill-restore.use-case.spec.ts && pnpm typecheck && pnpm lint`
Expected: `Tests: 6 passed, 6 total` (drill 2, restore 4); type-check and lint silent.

- [ ] **Step 5: Commit**

```bash
cd ..
git add v2/deploy/ops/src/application/drill.use-case.ts v2/deploy/ops/src/application/restore.use-case.ts v2/deploy/ops/src/application/drill-restore.use-case.spec.ts
git commit -m "feat(v2-ops): monthly restore drill in a sandbox and a restore that holds the AI before any service starts"
cd v2
```

---

### Task 12: Secrets, env files, the machine audit and the disk budget as use cases

Spec T18, §10.2, D61 (generate what the machine can generate; take what only the owner has from standard input; never print a value), §13.2 rule 10 at install time (the machine's env files against the release's templates), §10.1/§10.5/§12.4 (the machine half of the security review), §9.7 (the disk budget). `SecretsUseCase.init` creates every missing generated secret of the requested scopes — nkey seeds copied from the keys the release's `nats-provision` image generated (plan 01b `keygen`), database URLs with a fresh 48-hex password, key rings with kid `k<YYYYMMDD>-<6 hex>`, the PostgreSQL superuser password — in a directory closed to everyone but the reader, and lists the operator-provided ones still missing (the seed operator's password, the Anthropic key, the tunnel token, the backup credentials).

**Files:**
- Create: `v2/deploy/ops/src/application/secrets.use-case.ts`, `v2/deploy/ops/src/application/host-checks.use-case.ts`
- Test: `v2/deploy/ops/src/application/secrets-hostchecks.use-case.spec.ts`

**Interfaces:**
- Consumes: plan 01a — `TCP_PORTS` (`@jeeta/contracts`, contracts §9.1); Tasks 2, 3, 4, 6, 7 — `contentProblem`, `databaseUrl`, `newKeyRing`, `permissionProblem`, `SECRET_FILES`, `secretDir`, `SecretFileDef`, `SecretOwner`, `SecretScope`, `compareEnv`, `envFileKeys`, `parseEnvTemplate`, `EnvDrift`, every `audit*` evaluator, `DISK_BUDGET`, `evaluateDiskBudget`, `formatBudget`, the ports `FileSystem`, `Random`, `Logger`, `ReleaseStore`, `HostProbe`.
- Produces (`secrets.use-case.ts`): `interface NatsKeyStore { ensure(provisionImage): Promise<OpsResult<void>>; seed(user): Promise<string | null> }`, `interface SecretsDeps { files; random; natsKeys; clock; logger }`, `interface InitReport { created; toPut; skipped }`, `class SecretsUseCase { init(provisionImage, scopes); check(scopes): Promise<string[]>; put(id, content) }` (codes `SECRETS_INVALID`, `UNKNOWN_SECRET`, `GENERATED_SECRET`).
- Produces (`host-checks.use-case.ts`): `class EnvUseCase { init(tag): Promise<string[]>; check(tag): Promise<EnvDrift[]> }` (deps `{ releases, files, envDir }`), `class AuditUseCase { execute(): Promise<AuditFinding[]> }` (deps `{ probe, secretProblems }`; findings A1–A14), `class DiskBudgetUseCase { execute(): Promise<{ text; over }> }` (deps `{ probe, files }`).

- [ ] **Step 1: Write the failing test**

`v2/deploy/ops/src/application/secrets-hostchecks.use-case.spec.ts` (`SU` + 56 `A`s is a syntactically valid but meaningless nkey seed):

```ts
import { FakeClock, ok } from '@jeeta/kernel';
import { SECRET_FILES } from '../domain/secrets';
import { AuditUseCase, DiskBudgetUseCase, EnvUseCase } from './host-checks.use-case';
import { SecretsUseCase, type NatsKeyStore } from './secrets.use-case';
import type { HostProbe } from './ports';
import { FakeMachine, silentLogger } from '../../test/unit/fake-machine';

const SEED = 'SU' + 'A'.repeat(56);
const natsKeys = (calls: string[]): NatsKeyStore => ({
  ensure: (image) => { calls.push(`natsKeys.ensure ${image}`); return Promise.resolve(ok(undefined)); },
  seed: () => Promise.resolve(SEED),
});

describe('secret files (spec §10.2, D61)', () => {
  it('init generates every machine secret of the stack, 0400 under its reader, and lists what the owner must type', async () => {
    const clock = new FakeClock('2026-10-03T00:00:00.000Z');
    const fm = new FakeMachine(clock);
    const uc = new SecretsUseCase({ files: fm, random: fm, natsKeys: natsKeys(fm.calls), clock, logger: silentLogger });
    const r = await uc.init('ghcr.io/acme/jeeta-v2-nats-provision@sha256:' + 'a'.repeat(64), ['stack']);
    expect(r.ok).toBe(true);
    if (!r.ok) return;
    expect(r.value.toPut).toEqual(['auth/seed_operator_password', 'agent/anthropic_api_key', 'cloudflared/tunnel_token']);
    expect(r.value.created).toHaveLength(SECRET_FILES.filter((s) => s.scope === 'stack' && s.secret.kind !== 'provided').length);
    expect(fm.calls).toContain('fs.ensureDir /etc/jeeta/secrets/mail 700 10120');
    expect(fm.calls).toContain('fs.write /etc/jeeta/secrets/mail/database_url 400 10120');
    expect(fm.calls).toContain('fs.write /etc/jeeta/nats/provisioner.nk 400 10200');
    expect(fm.calls).toContain('fs.write /etc/jeeta/breakglass.nk 400 0');
    expect(fm.files.get('/etc/jeeta/secrets/auth/secret_keys')?.content).toBe(`k20261003-ababab:${'A'.repeat(43)}=`);
    expect(await uc.check(['stack'])).toEqual([
      'auth/seed_operator_password: missing (jeeta-ops secrets put auth/seed_operator_password)',
      'agent/anthropic_api_key: missing (jeeta-ops secrets put agent/anthropic_api_key)',
      'cloudflared/tunnel_token: missing (jeeta-ops secrets put cloudflared/tunnel_token)',
    ]);
    fm.calls = [];
    expect((await uc.init('x', ['stack'])).ok).toBe(true);
    expect(fm.calls.filter((c) => c.startsWith('fs.write'))).toEqual([]);
  });
  it('put takes only operator secrets, checks their shape and never echoes them', async () => {
    const clock = new FakeClock();
    const fm = new FakeMachine(clock);
    const uc = new SecretsUseCase({ files: fm, random: fm, natsKeys: natsKeys(fm.calls), clock, logger: silentLogger });
    expect(await uc.put('agent/anthropic_api_key', 'short\n')).toMatchObject({ ok: false, error: { code: 'SECRETS_INVALID', message: 'agent/anthropic_api_key: shorter than 20 characters' } });
    expect(await uc.put('mail/database_url', 'x'.repeat(40))).toMatchObject({ ok: false, error: { code: 'GENERATED_SECRET' } });
    expect(await uc.put('agent/anthropic_api_key', `${'k'.repeat(40)}\n`)).toEqual({ ok: true, value: undefined });
    expect(fm.files.get('/etc/jeeta/secrets/agent/anthropic_api_key')?.content).toBe('k'.repeat(40));
    expect(fm.calls).toContain('fs.write /etc/jeeta/secrets/agent/anthropic_api_key 400 10150');
  });
  it('check names a wrong mode, a wrong owner and a wrong shape', async () => {
    const clock = new FakeClock();
    const fm = new FakeMachine(clock);
    fm.files.set('/etc/jeeta/secrets/gateway/nats_seed', { content: 'nope', facts: { uid: 0, gid: 0, mode: 0o100644, parentMode: 0o40700 } });
    const uc = new SecretsUseCase({ files: fm, random: fm, natsKeys: natsKeys(fm.calls), clock, logger: silentLogger });
    const problems = await uc.check(['stack']);
    expect(problems).toContain('gateway/nats_seed: mode 0644 (want 0400)');
    expect(problems).toContain('gateway/nats_seed: not an nkey user seed');
  });
});

describe('env files, audit and disk budget', () => {
  it('env init copies missing templates (0644, not the phone’s) and check reports drift', async () => {
    const fm = new FakeMachine(new FakeClock());
    fm.envTemplatesByTag.set('jeeta2-0.2.0', [{ name: 'mail', text: 'NATS_URL=nats://nats:4222\n' }, { name: 'phone', text: 'NATS_URL=x\n' }]);
    const uc = new EnvUseCase({ releases: fm.asReleases(), files: fm, envDir: '/etc/jeeta/env' });
    expect(await uc.init('jeeta2-0.2.0')).toEqual(['/etc/jeeta/env/mail.env']);
    expect(fm.calls).toContain('fs.write /etc/jeeta/env/mail.env 644 0');
    expect(await uc.check('jeeta2-0.2.0')).toEqual([{ file: 'mail', missing: ['NATS_URL'], unknown: [], duplicated: [], secretLooking: [] }]);
  });
  it('audit runs every check and fails A14 on a secret problem', async () => {
    const probe: HostProbe = {
      command: (file) => Promise.resolve(file === 'timedatectl' ? 'NTPSynchronized=yes' : ''),
      file: () => Promise.resolve(null),
      http: (url) => Promise.resolve(url.endsWith('/api/auth/me') ? { status: 403, headers: {}, body: '' } : null),
      containerFacts: () => Promise.resolve([]),
      du: () => Promise.resolve(null),
      containerLogSizes: () => Promise.resolve([]),
    };
    const findings = await new AuditUseCase({ probe, secretProblems: () => Promise.resolve(['x: missing']) }).execute();
    expect(findings.map((f) => f.id)).toEqual(['A1', 'A2', 'A3', 'A4', 'A5', 'A6', 'A8', 'A9', 'A10', 'A11', 'A12', 'A13', 'A14']);
    expect(findings.find((f) => f.id === 'A12')?.state).toBe('pass');
    expect(findings.find((f) => f.id === 'A14')).toMatchObject({ state: 'fail', detail: 'x: missing' });
  });
  it('disk budget reads each item and the disk', async () => {
    const fm = new FakeMachine(new FakeClock());
    fm.disk = { usedPct: 81, freeBytes: 1 };
    const probe: HostProbe = {
      command: () => Promise.resolve(null), file: () => Promise.resolve(null), http: () => Promise.resolve(null), containerFacts: () => Promise.resolve([]),
      du: (p) => Promise.resolve(p.includes('nats-data') ? 6 * 1024 ** 3 : 1024), containerLogSizes: () => Promise.resolve([]),
    };
    const r = await new DiskBudgetUseCase({ probe, files: fm }).execute();
    expect(r.over).toBe(true);
    expect(r.text).toMatch(/^disk 81\.0 % used \(P2\)$/m);
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run: `pnpm --filter @jeeta/ops exec jest --config jest.config.cjs src/application/secrets-hostchecks.use-case.spec.ts`
Expected: FAIL — `Cannot find module './host-checks.use-case' from 'src/application/secrets-hostchecks.use-case.spec.ts'`.

- [ ] **Step 3: Implement**

`v2/deploy/ops/src/application/secrets.use-case.ts`:

```ts
// v2/deploy/ops/src/application/secrets.use-case.ts — the machine's secret files (spec T18, §10.2, D61): generate what the
// machine can generate, take what only the owner has from standard input, check owner, mode and shape, and never print
// a value.
import { err, ok, type Clock } from '@jeeta/kernel';
import {
  contentProblem, databaseUrl, newKeyRing, permissionProblem, SECRET_FILES, secretDir, type SecretFileDef, type SecretOwner, type SecretScope,
} from '../domain/secrets';
import { opsError, type FileSystem, type Logger, type OpsResult, type Random } from './ports';

/** The nkey seeds of every NATS user, made by the release's nats-provision image (`keygen`, plan 01b) in NATS_KEYS_DIR. */
export interface NatsKeyStore {
  ensure(provisionImage: string): Promise<OpsResult<void>>;
  seed(user: string): Promise<string | null>;
}
export interface SecretsDeps { files: FileSystem; random: Random; natsKeys: NatsKeyStore; clock: Clock; logger: Logger }
export interface InitReport { created: string[]; toPut: string[]; skipped: string[] }

export class SecretsUseCase {
  constructor(private readonly d: SecretsDeps) {}

  /** Creates every missing generated secret of the given scopes; lists the operator-provided ones still missing. */
  async init(provisionImage: string, scopes: readonly SecretScope[]): Promise<OpsResult<InitReport>> {
    const { d } = this;
    const keys = await d.natsKeys.ensure(provisionImage);
    if (!keys.ok) return keys;
    const report: InitReport = { created: [], toPut: [], skipped: [] };
    for (const def of SECRET_FILES) {
      if (!scopes.includes(def.scope)) { report.skipped.push(def.id); continue; }
      if ((await d.files.facts(def.path)) !== null) continue;
      if (def.secret.kind === 'provided') { report.toPut.push(def.id); continue; }
      const content = await this.generate(def);
      if (content === null) return err(opsError('SECRETS_INVALID', `${def.id}: no nkey seed for ${def.secret.kind === 'nkey-seed' ? def.secret.user : '?'}`));
      const written = await this.write(def, content);
      if (!written.ok) return written;
      report.created.push(def.id);
    }
    d.logger.info('secrets init', { created: report.created.length, toPut: report.toPut });
    return ok(report);
  }

  /** Every problem of the given scopes, one line each, without content. */
  async check(scopes: readonly SecretScope[]): Promise<string[]> {
    const { d } = this;
    const problems: string[] = [];
    for (const def of SECRET_FILES.filter((s) => scopes.includes(s.scope))) {
      const facts = await d.files.facts(def.path);
      if (facts === null) { problems.push(`${def.id}: missing (${def.secret.kind === 'provided' ? `jeeta-ops secrets put ${def.id}` : 'jeeta-ops secrets init'})`); continue; }
      const uid = await this.uidOf(def.owner);
      if (uid === null) { problems.push(`${def.id}: the user jeeta-phone does not exist`); continue; }
      const permission = permissionProblem(def, facts, () => uid);
      if (permission !== null) problems.push(`${def.id}: ${permission}`);
      const content = (await d.files.readText(def.path)) ?? '';
      const shape = contentProblem(def, content.replace(/\n$/, ''));
      if (shape !== null) problems.push(`${def.id}: ${shape}`);
    }
    return problems;
  }

  /** Stores an operator-provided secret read from standard input (never echoed, never logged). */
  async put(id: string, content: string): Promise<OpsResult<void>> {
    const def = SECRET_FILES.find((s) => s.id === id);
    if (def === undefined) return err(opsError('UNKNOWN_SECRET', `no secret ${id}; known: ${SECRET_FILES.filter((s) => s.secret.kind === 'provided').map((s) => s.id).join(', ')}`));
    if (def.secret.kind !== 'provided') return err(opsError('GENERATED_SECRET', `${id} is generated by jeeta-ops secrets init; it is not typed in`));
    const value = content.replace(/\r?\n$/, '');
    const shape = contentProblem(def, value);
    if (shape !== null) return err(opsError('SECRETS_INVALID', `${id}: ${shape}`));
    return this.write(def, value);
  }

  private async generate(def: SecretFileDef): Promise<string | null> {
    const { d } = this;
    switch (def.secret.kind) {
      case 'nkey-seed': return d.natsKeys.seed(def.secret.user);
      case 'database-url': return databaseUrl(def.secret.service, d.random.hex(24), def.secret.host);
      case 'key-ring': return newKeyRing(d.clock.wallNowIso(), d.random.hex(3), d.random.base64(32));
      case 'password': return d.random.hex(24);
      case 'provided': return null;
    }
  }

  private async write(def: SecretFileDef, content: string): Promise<OpsResult<void>> {
    const uid = await this.uidOf(def.owner);
    const dir = secretDir(def.path);
    const dirUid = await this.uidOf(dir.owner === 'reader' ? def.owner : dir.owner);
    if (uid === null || dirUid === null) return err(opsError('SECRETS_INVALID', `${def.id}: the user jeeta-phone does not exist (install the phone host stack first)`));
    await this.d.files.ensureDir(dir.path, { mode: dir.mode, uid: dirUid, gid: dirUid });
    await this.d.files.writeAtomic(def.path, content, { mode: 0o400, uid, gid: uid });
    return ok(undefined);
  }

  private async uidOf(o: SecretOwner): Promise<number | null> {
    if (o === 'root') return 0;
    if (o === 'jeeta-phone') return this.d.files.uidOf('jeeta-phone');
    return o.uid;
  }
}
```

`v2/deploy/ops/src/application/host-checks.use-case.ts`:

```ts
// v2/deploy/ops/src/application/host-checks.use-case.ts — `jeeta-ops env init|check`, `jeeta-ops audit` and
// `jeeta-ops disk-budget`: the machine's env files against a release, the machine half of the security review
// (v2/docs/security/internet-facing-path.md) and the disk budget of spec §9.7.
import { TCP_PORTS } from '@jeeta/contracts';
import {
  auditContainers, auditDiskEncryption, auditDockerDaemon, auditFirewall, auditGatewayEdge, auditHeldPackages, auditJournald, auditListeners,
  auditMetricsText, auditNoRunner, auditSshd, auditTimeSync, auditUnattendedUpgrades, type AuditFinding,
} from '../domain/audit';
import { DISK_BUDGET, evaluateDiskBudget, formatBudget } from '../domain/disk-budget';
import { compareEnv, envFileKeys, parseEnvTemplate, type EnvDrift } from '../domain/env-file';
import type { FileSystem, HostProbe, ReleaseStore } from './ports';

export class EnvUseCase {
  constructor(private readonly d: { releases: ReleaseStore; files: FileSystem; envDir: string }) {}

  /** Copies every template the machine does not have yet to /etc/jeeta/env/<name>.env (0644: no secrets in env, D61). */
  async init(tag: string): Promise<string[]> {
    const created: string[] = [];
    await this.d.files.ensureDir(this.d.envDir, { mode: 0o755, uid: 0, gid: 0 });
    for (const t of await this.d.releases.envTemplates(tag)) {
      if (t.name === 'phone') continue; // /etc/jeeta/phone/phone.env belongs to the phone host install (plan 05)
      const target = `${this.d.envDir}/${t.name}.env`;
      if ((await this.d.files.facts(target)) !== null) continue;
      await this.d.files.writeAtomic(target, t.text, { mode: 0o644, uid: 0, gid: 0 });
      created.push(target);
    }
    return created;
  }

  async check(tag: string): Promise<EnvDrift[]> {
    const drifts: EnvDrift[] = [];
    for (const t of await this.d.releases.envTemplates(tag)) {
      const actual = await this.d.releases.machineEnv(t.name);
      if (actual === null && t.name === 'phone') continue;
      const template = parseEnvTemplate(t.text, `${t.name}.env.example`);
      drifts.push(actual === null ? { file: t.name, missing: template.required, unknown: [], duplicated: [], secretLooking: [] }
        : compareEnv(t.name, template, envFileKeys(actual, t.name)));
    }
    return drifts;
  }
}

/** The services whose /metrics the audit reads on the host loopback (contracts §9.1; the phone's too). */
const METRICS_PORTS = TCP_PORTS.filter((p) => p.probe === 'http' && p.httpPath === '/health/ready');

export class AuditUseCase {
  constructor(private readonly d: { probe: HostProbe; secretProblems: () => Promise<string[]> }) {}

  async execute(): Promise<AuditFinding[]> {
    const p = this.d.probe;
    const findings: AuditFinding[] = [
      auditListeners((await p.command('ss', ['-H', '-ltn'])) ?? ''),
      auditFirewall((await p.command('ufw', ['status', 'verbose'])) ?? ''),
      auditSshd((await p.command('sshd', ['-T'])) ?? ''),
      auditDockerDaemon(await p.file('/etc/docker/daemon.json')),
      auditContainers(await p.containerFacts()),
    ];
    const edge = await p.http('http://127.0.0.1:4100/api/auth/me');
    findings.push(auditGatewayEdge(edge?.status ?? null, edge?.headers ?? {}));
    for (const port of METRICS_PORTS) {
      const metrics = await p.http(`http://127.0.0.1:${port.hostPort}/metrics`);
      if (metrics !== null) findings.push(auditMetricsText(port.owner, metrics.body));
    }
    const root = ((await p.command('findmnt', ['-n', '-o', 'SOURCE', '/'])) ?? '').trim();
    findings.push(auditDiskEncryption(root === '' ? '' : ((await p.command('lsblk', ['-J', '-s', '-o', 'NAME,TYPE', root])) ?? '')));
    findings.push(auditUnattendedUpgrades(await p.file('/etc/apt/apt.conf.d/20auto-upgrades')));
    findings.push(auditHeldPackages((await p.command('apt-mark', ['showhold'])) ?? ''));
    findings.push(auditNoRunner((await p.command('systemctl', ['list-units', '--all', '--plain', '--no-legend'])) ?? ''));
    findings.push(auditTimeSync((await p.command('timedatectl', ['show', '-p', 'NTPSynchronized'])) ?? ''));
    findings.push(auditJournald(await p.file('/etc/systemd/journald.conf.d/50-jeeta.conf')));
    const secrets = await this.d.secretProblems();
    findings.push({ id: 'A14', title: 'secret files: present, 0400, owned by their reader', state: secrets.length === 0 ? 'pass' : 'fail', detail: secrets.join('; ') || 'ok' });
    return findings;
  }
}

export class DiskBudgetUseCase {
  constructor(private readonly d: { probe: HostProbe; files: FileSystem }) {}

  async execute(): Promise<{ text: string; over: boolean }> {
    const readings = [];
    for (const item of DISK_BUDGET.filter((b) => b.id !== 'container-logs')) readings.push({ id: item.id, bytes: await this.d.probe.du(item.path) });
    const lines = evaluateDiskBudget(readings, await this.d.probe.containerLogSizes());
    const disk = await this.d.files.diskUsage('/');
    return { text: formatBudget(lines, disk.usedPct), over: lines.some((l) => l.over) };
  }
}
```

- [ ] **Step 4: Run it and see it pass**

Run: `pnpm --filter @jeeta/ops test && pnpm typecheck && pnpm lint`
Expected: `Tests: 6 passed` for this suite; the whole unit lane of the package `Tests: 113 passed, 113 total` (18 + 22 + 6 + 9 + 7 + 8 + 5 + 15 + 2 + 9 + 6 + 6 across 16 suites); type-check and lint silent.

- [ ] **Step 5: Commit**

```bash
cd ..
git add v2/deploy/ops/src/application/secrets.use-case.ts v2/deploy/ops/src/application/host-checks.use-case.ts v2/deploy/ops/src/application/secrets-hostchecks.use-case.spec.ts
git commit -m "feat(v2-ops): secret files, env files, the machine audit and the disk budget as use cases"
cd v2
```

---

Part 2 (`2026-10-02-jeeta-v2-10-operations-baseline-part-2.md`) continues with Task 13.
