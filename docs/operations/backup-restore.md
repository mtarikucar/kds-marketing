# Backup and isolated recovery

The owner checks recovery daily and performs and records **both** a logical restore
and a PITR drill monthly. Targets are RPO **24 hours**, RTO **1 hour**. A timer firing,
a successful database connection, or a copied dump is not evidence of recovery.
The shell scripts require Bash, GNU coreutils/findutils, util-linux (`flock`), and
matching PostgreSQL 16 client/server tools. Run backup as the recovery operator;
run drills as an unprivileged owner of an explicitly disposable cluster.

## Recovery material and custody

Mount protected storage separately at `/var/backups/jeeta/{logical,base,wal}`.
Backups contain customer data and sealed secrets: directories are 0700, files 0600.
Copy verified sets and WAL off the database machine using the owner's protected
backup destination; this script does not provision off-site storage. Keep the
**same master key** in a password manager with controlled recovery access, separate
from backup sets. A newly generated key cannot recover existing credentials.
Record the nonsecret key identifier; never put the key in a manifest, command
argument, report, Git, or a journal. Retain each historical key while its recovery
sets are retained. Test password-manager recovery during the monthly drill.

A release at `/opt/jeeta/current` must include `REVISION` (one revision identifier),
`migrations/*.up.sql` and `*.down.sql`, `scripts/backup.sh`, and
`scripts/restore-drill.sh`. A recovery set records format/kind, source installation
ID, revision, key ID, start/completion UTC timestamps, latest schema version, exact
applied migration versions, release migration SHA-256 hashes, file metadata and a
full file checksum inventory, database encoding, locale provider, collation and
ctype settings, and stored/actual collation versions. The database's successful `_sqlx_migrations` version
set must exactly match that release. `COMPLETE` is written only after verification;
a set-level `FAILED` forbids restore. A root-level `FAILED` records an operational
failure (such as restart or status publication) without invalidating an already
verified `COMPLETE` set. Its database/files remain recoverable and count toward
retention; the overall run still fails and leaves the previous success status. Checksums detect corruption, not malicious replacement:
protect the recovery storage and hooks against writes by tenants and app processes.
`panel/dist` is replaceable release content, not FileStore evidence.

## Daily backup and quiesce bracket

Install the packaged `/opt/jeeta/current/deploy/jeeta-backup.service` and timer in
systemd's unit directory. Create the directories in `ReadWritePaths` before enabling
the timer. The lock directory `/run/jeeta-recovery` is recreated by the unit itself
(`RuntimeDirectory=`, preserved between runs), because `/run` is empty after a boot. `/etc/jeeta/recovery.env` is root-owned 0600; its values are systemd
EnvironmentFile entries (no shell expansion):

```ini
JEETA_RELEASE_DIR=/opt/jeeta/current
JEETA_FILES_DIR=/var/lib/jeeta/files
JEETA_SOURCE_ID=primary-installation
JEETA_MASTER_KEY_ID=owner-key-v1
JEETA_RECOVERY_STATUS_DIR=/var/lib/jeeta/recovery-status
JEETA_BASE_ROOT=/var/backups/jeeta/base
JEETA_WAL_ARCHIVE_DIR=/var/backups/jeeta/wal
JEETA_BASE_RETENTION=2
JEETA_STATUS_GROUP=jeeta
JEETA_LOCK_DIR=/run/jeeta-recovery
JEETA_CONTROL_HOOK=/etc/jeeta/recovery-control
PGSERVICEFILE=/etc/jeeta/pg_service.conf
PGPASSFILE=/etc/jeeta/pgpass
```

Use a protected libpq `jeeta_backup` service and passfile, not `PGPASSWORD`, passwords
in URLs, or positional secrets. The backup role must be able to read all tenant
rows for a complete dump and take replication backups; it is **not** an application
credential. Ordinary application roles remain NOSUPERUSER NOBYPASSRLS. Restrict the
backup connection using PostgreSQL access rules and local sockets where possible.

For a manual run, `JEETA_RECOVERY_CONFIG=/etc/jeeta/recovery.env` reads the same
unquoted `NAME=value` format; it never evaluates shell commands or expansions.
Paths containing spaces work for backup, but physical restore paths must use
letters/digits, `/`, `.`, `_`, and `-` because PostgreSQL restore_command is a shell
command. Do not use shell quoting syntax inside the manual config.

Provision `/etc/jeeta/recovery-control` as a root-owned 0700 executable. It accepts
exactly one operation, must fail on errors, and must implement these contracts:

1. `block`: block public and webhook ingress at the proxy, including direct paths.
2. `stop`: `systemctl stop jeeta.service`, waiting for its shutdown grace to finish.
3. `assert_quiesced`: independently verify ingress is blocked and the app stopped.
4. `start`: `systemctl start jeeta.service`, verify readiness while ingress is blocked.
5. `unblock`: reopen ingress only after start succeeded.

The ingress implementation depends on the installed proxy, so it is deliberately
an operator-supplied executable, not an assumed firewall command. Use a local proxy
control socket accessible to the service sandbox. The unit grants no firewall or
kernel administration capability. Do not implement any of these operations as a
no-op in production. A backup failure leaves ingress blocked and the app stopped
(or still blocked if restart was attempted); inspect private diagnostics, resolve
the failure, and rerun or deliberately recover service under the owner's control.
No trap automatically resumes traffic after an error.

The script takes an installation-wide lock under `/run/jeeta-recovery`, keyed by
`JEETA_SOURCE_ID` independently of the destination. All invocations for one source
must share that source ID and lock directory; `JEETA_LOCK_DIR` is overridden only
for disposable tests or a consistently configured installation. It blocks ingress and stops the app, then runs
`pg_dump --format=custom --dbname=service=jeeta_backup` and snapshots
`JEETA_FILES_DIR` in the same write-free interval. It verifies the dump catalog,
release schema, file inventory and database archive checksums before restarting
and reopening ingress. Sunday adds a **physical** `pg_basebackup` and
`pg_verifybackup` within that bracket; the nightly logical backup still occurs.
Schedule is Sunday UTC, whereas the systemd daily timer uses the host's timezone
at 02:00. `JEETA_PHYSICAL_SCHEDULE=always` requests a base refresh; `never` is useful
only for isolated testing, not the production schedule. Base backups may lengthen
the maintenance interval: measure it before rollout.

## Continuous WAL and retention

On the source PostgreSQL cluster enable `wal_level=replica`, `archive_mode=on`, and
an archive command that returns success **only after durable archive storage has
accepted the exact WAL bytes**. Enable an appropriate `archive_timeout` so low
traffic still archives within the required RPO. Use the PostgreSQL owner's
protected, append-only archive directory; never overwrite an existing WAL filename
with different bytes. Archive settings and storage must be monitored independently
of the nightly timer. `pg_basebackup`'s streamed starting WAL makes a complete base,
but future PITR requires the continuous archive. Test archive-command failure and
disk-full alerts when commissioning the deployment.

The script retains complete logical sets for the newest 30 distinct backup days, pruning
older complete sets only after a newer full backup verifies and the app is running again:
this reads every kept set anew, which takes minutes. Corrupt, foreign-installation,
incomplete and failed sets are retained for inspection and never consume the valid-set quota.

Bases and WAL are bounded by count: after a physical set has been written and verified,
the run keeps the WAL archive needed by the newest `JEETA_BASE_RETENTION` (default 2)
complete, verified physical sets of this installation in `JEETA_BASE_ROOT`, ordered by
the timestamp in the set name and, within one second, by the label's WAL start. It finds
the N-th newest such set, matches the first line of its `base/backup_label` with the
archived `<segment>.<offset>.backup` history file in `JEETA_WAL_ARCHIVE_DIR`, and runs
`pg_archivecleanup <archive> <history file>`: only segments (and `.partial` files) before
that base's starting segment are removed. History, timeline and temporary files stay.
Verified physical sets of this installation older than the N-th are then removed;
corrupt, foreign, incomplete and failed sets are kept for inspection, as for logical sets.
With weekly bases and N=2 the point-in-time window is one to two weeks; logical sets still
cover 30 days. Retention refuses and removes nothing when the newest base does not verify,
fewer than N bases verify, the N-th base's history file is missing or does not match, or
`pg_archivecleanup` is unavailable (it is looked up on `PATH`, then in
`/usr/lib/postgresql/16/bin`). A refusal or error is logged to the journal as
`recovery: WAL retention skipped: ...`; it never fails the backup or blocks ingress.
Without `JEETA_WAL_ARCHIVE_DIR` the archive is not touched. Preview or rerun by hand with
`JEETA_RECOVERY_CONFIG=/etc/jeeta/recovery.env /opt/jeeta/current/scripts/wal-retention.sh --dry-run`
(drop `--dry-run` to apply; exit status 3 means refused). It takes the same installation
lock as the backup. The off-site copy must still hold every segment it needs before the
local archive is pruned; alert on disk usage and archiver failures as before.

### The copy away from the server

`JEETA_OFFSITE_HOOK` in the recovery config names an owner-only executable. After each
verified backup, with the app already running again, `backup.sh` calls it with the path
of the new logical set. The hook sends the set to the other place and succeeds only once
that place holds it. Then `offsite-status.json` (`{"copied_at":"..."}`) is written to
`JEETA_RECOVERY_STATUS_DIR`, and the health answer and the Health screen show its age:
`ok` up to 48 hours, `degraded` after that, and no date (the screen says "None") where no
copy was ever recorded.
A failing hook is logged, leaves the old marker to age, and never fails the backup.
`jeeta_offsite_healthy` carries the same state in `/metrics`. Without the hook the state
stays `unknown`: a copy made by other means does not count until it writes the marker.

Production's hook is `scripts/offsite-copy.sh`, set up by every deploy (`ci-deploy.sh offsite-copy`, which
writes `/etc/jeeta/offsite.env` and the hook). It encrypts each file for `deploy/offsite-recipient.asc` with
`gpg` and sends it to the store in `cloud/backups`. The private half of that key is never on the server, so the
server cannot read what it sent. The database, the lists and the server's settings (`jeeta.env`, with the
master key) go every night; a file of a business goes once and is named by its content. The set itself goes
last, so that a set the store lists has all its files. The store takes nothing more once the account nears what is free; then the hook fails
and the off-site age grows.

`scripts/offsite-fetch.sh <config> <empty directory> [set]` brings a set back where the private key is, proves it
with the set's own checksums and puts the settings beside it as `<directory>.settings.env`. Its config:

```ini
JEETA_OFFSITE_URL=https://backups.jeetagrowth.com
JEETA_OFFSITE_KEY=<from /etc/jeeta/offsite.env>
JEETA_OFFSITE_SECRET_KEY=/path/to/the/private/key
JEETA_OFFSITE_CACHE=/path/for/the/encrypted/parts
```

What comes out is an ordinary recovery set for `restore-drill.sh`. Since the settings travel with the sets, the
private key now guards the master key too: keep it, and a second copy of it, away from the server and the store.

### The second machine opens it every night

`scripts/standby.sh prove <config>` does on another computer what a lost server would ask for: it brings the
newest set, puts the database into a new PostgreSQL 16 that only listens on a private socket, and lets the release
that made the copy check it (`recovery-verify`: migrations, row security, the master key). Then it deletes everything
readable and tells the store (`PUT /proofs/<set>`). The server reads that with its next copy
(`restore-status.json`, `{"proven_at":"..."}`): the Health screen shows it, `ok` up to 50 hours, so a night that failed shows a night later, and
`jeeta_restore_proof_healthy` carries it in `/metrics`. Jeeta is not started and nothing is sent to anybody.

Its config is `offsite-fetch.sh`'s with these lines added; `deploy/standby/` holds the timer and the service
(`standby.sh`, `offsite-fetch.sh`, `backup.sh` and the config go to `~/.config/jeeta-backups`; a person's own, `systemctl --user`; `loginctl enable-linger` keeps them while nobody is signed in):

```ini
JEETA_STANDBY_DIR=/path/with/room/for/twice/the/files
JEETA_STANDBY_POSTGRES=/usr/lib/postgresql/16/bin
# Only for a PostgreSQL unpacked outside the system:
JEETA_STANDBY_POSTGRES_LIBS=/path/to/its/libraries
# The server's name in ~/.ssh/config, to bring the release that made the copy:
JEETA_STANDBY_SERVER=server
```

### When the server is gone

What came in after the last copy (02:00 the night before, at worst) is lost to the second machine, so this is a
person's decision and never happens by itself. First make sure the old server cannot come back by itself (switch it
off at its provider): its jobs and the second machine's would answer the same customers twice. Then two steps:

1. On the second machine: `standby.sh take-over <config>`. It refuses while anybody still answers at the public address, opens
   the newest copy, and runs Jeeta on it with its jobs on, behind a Cloudflare tunnel; no port of the machine is opened. It runs until it
   is stopped, and goes on with its own records when it is started again. The release that made the copy has to be
   here already: `prove` brings it every night. Where it is not, name an older set after the config.
2. The workflow "Standby" (`.github/workflows/standby.yml`) with `second-machine`: a Worker passes everything that
   comes to the public address on to the tunnel. Providers, agents and people keep their addresses.

The tunnel leads to `http://127.0.0.1:8090` (`JEETA_STANDBY_PORT`) and has to set the public host as its `Host` header
(`httpHostHeader`): Jeeta refuses a host it does not know. The public start page is deployed apart from Jeeta and is
not in a copy.

More lines for the config:

```ini
JEETA_STANDBY_PUBLIC_URL=https://<public-host>
JEETA_STANDBY_TUNNEL_TOKEN=/path/to/the/tunnel/token
JEETA_STANDBY_CLOUDFLARED=/path/to/cloudflared
```

The way back: stop the take-over; `standby.sh hand-back <config>` writes its database out and names the two things the
server needs; bring them there, start the server with its jobs, and run the workflow with `server`. Delete the folder it
names once the server serves. Until then no copy leaves the second machine, so do not stay there longer than needed.

`standby.sh drill <config>` opens the copy and starts Jeeta with its jobs off and no tunnel, then deletes everything.
With `JEETA_STANDBY_DRILL_SECONDS` in the config it first stays behind the tunnel for that long: the workflow's `trial`
needs that, and turns one unused path only.

To start Jeeta itself on a copy by hand, give it `JEETA_JOBS_ENABLED=false`, a network of its own without a way out,
and an `https://` `JEETA_PUBLIC_BASE_URL` (a `http://127.0.0.1` one is refused with a general startup error).

Keep FileStore files append-only throughout the retained PITR window. A base's
file snapshot can only support targets whose references exist in that snapshot.
For later targets with newly created files, retain a matching checksum-verified
file snapshot and supply that snapshot as `JEETA_PITR_FILES_DIR` (record its provenance); never delete referenced evidence to make a drill
pass. Missing references must fail. The supplemental directory must contain `files/` and a
`SHA256SUMS` inventory covering every file below it (excluding the inventory itself); no provider fetch fills missing files.

The businesses' own modules (`own-modules/` below `JEETA_FILES_DIR`) are the exception: their
SQLite files change in place. A point-in-time target therefore gets them as they were at the
snapshot it uses, not at the target; choose the snapshot nearest to the target.

## Logical restore path

A logical dump restores into a newly initialized cluster. **WAL is never replayed
onto a logical dump.** Use the matching release, separately retrieved key and an
empty disposable target, in a network namespace with **only loopback** (for
example a container started with `--network none`, with no published ports).
The script additionally binds PostgreSQL only to a private Unix socket. It refuses
any other network interface, production/non-loopback origin, source installation
ID, overlapping source/target path, nonempty target, symlinks/special files in
recovery sets, wrong release/migration inventory, or missing/mismatched key ID.
Jobs must be explicitly disabled. It never starts `jeeta serve`, so auto-migration
cannot run before release validation and no scheduler/provider retries can occur.

Create a protected 0600 target config (literal, unquoted `NAME=value`):

```ini
JEETA_TARGET_DIR=/work/disposable-logical
JEETA_TARGET_ID=monthly-drill-unique
JEETA_DISPOSABLE=yes
JEETA_JOBS_ENABLED=false
JEETA_PUBLIC_ORIGIN=http://127.0.0.1:8080
JEETA_RELEASE_DIR=/work/matching-release
JEETA_MASTER_KEY_FILE=/work/protected-key
JEETA_MASTER_KEY_ID=owner-key-v1
JEETA_INTEGRITY_HOOK=/work/protected-integrity-check
JEETA_SEALED_CANARY_CHECK_HOOK=/work/protected-sealed-canary-check
```

Invoke `/opt/jeeta/current/scripts/restore-drill.sh <recovery-set> <target-config>`
as the unprivileged PostgreSQL cluster owner. No secrets are positional. Only
protected config and key **paths** appear above. The logical path initializes a
UTF-8 bootstrap cluster, creates the database with the source encoding, locale
provider and exact locale settings using template0, then calls the integrity hook's `prepare` operation to provision matching
roles, restores with `pg_restore --exit-on-error --no-owner`, then verifies actual
DB migration versions and exact encoding/locale/collation versions. The target
must have compatible libc/ICU locale data installed; unavailable or changed locales
fail the drill rather than silently changing text semantics. The privileged restore identity must never become the
application's role. Ownership/grants and FORCE RLS must be tested using ordinary
NOSUPERUSER NOBYPASSRLS roles.

Both hooks are required owner-only executables. Their stdout/stderr is suppressed
because decrypted material must not enter output. They receive libpq `PGHOST`
(private socket), `PGPORT`, `PGUSER`, `PGDATABASE`, plus `JEETA_DRILL_FILES_DIR` and
the protected config variables. They must exit nonzero on **any** failed invariant:

- Integrity `prepare`: create required ordinary roles for logical restore.
- Integrity `verify`: check two-tenant RLS with FORCE RLS enabled, file contents and
  every DB-to-file reference, ledger/payment/entitlement/status and code history,
  and preservation of unknown external sends without retry. Record safe counts
  only if needed. The role making tenant queries must not bypass RLS.
- Integrity `verify_pitr`: verify the synthetic pre-target marker exists and the
  post-target marker does not, using independently recorded expectations.
- `JEETA_SEALED_CANARY_CHECK_HOOK verify`: decrypt and compare a known sealed canary
  using the matching binary and recovered key, without printing either value.
  T072 supplies `jeeta recovery-verify`: exact successful sqlx versions/checksums,
  ordinary-role FORCE RLS, then AES-GCM decryption and constant-time equality.
  It never migrates, constructs provider clients, binds HTTP or starts jobs.
  An absent/failing hook always fails the drill.

## Physical PITR path

Choose a manifest with `kind=physical`. Prepare an immutable snapshot of the
matching WAL archive containing all segments/history through a marked restore
point. Generate `SHA256SUMS` over all files in that snapshot (relative sorted
filenames, `sha256sum`, excluding `SHA256SUMS` itself). Do not write this inventory
into the live archive destination. In addition to the logical config fields:

```ini
JEETA_TARGET_DIR=/work/disposable-pitr
JEETA_WAL_DIR=/work/verified-wal-snapshot
JEETA_WAL_TARGET_NAME=monthly_drill_target
JEETA_WAL_TARGET_TIME=2026-10-26T02:00:00Z
# Optional verified superset for files added after the base:
JEETA_PITR_FILES_DIR=/work/retained-files-snapshot
# If the source cluster superuser differs from the disposable OS account:
JEETA_RESTORE_ROLE=postgres
```

Create named restore points with `pg_create_restore_point` on the **disposable
source in tests**; record the actual UTC time and synthetic records before/after
that point. For an owner drill, use an independently recorded source marker and
target time; do not fabricate a target timestamp to satisfy RPO. Archive the WAL
containing both sides of the target before starting. Use the exact PostgreSQL
major version and compatible runtime/extension installation.

The physical path runs `pg_verifybackup`, copies the physical base, replaces all
source PostgreSQL configuration (including auto config and archive hooks), derives
only the required numeric connection/worker/WAL-sender/prepared-transaction/lock
capacity settings from `pg_controldata`, adds
`recovery.signal` and a fixed `restore_command`, and sets `recovery_target_name` and
`recovery_target_action=promote`. It waits for recovery to finish, validates the
restored schema and invariants, and requires `verify_pitr` to prove the selected
state. A missing segment, wrong timeline/target or post-target record fails the
drill. No source replication connection or source archive command is retained.
PostgreSQL stops on both success and failure; the files/report remain for inspection.

Reports contain only source revision, backup UTC time, named WAL target, integrity
and external key-hook outcome, elapsed seconds, observed data-loss interval and
RPO/RTO budgets. Physical data loss uses PostgreSQL's last replayed transaction
timestamp, not merely the operator-supplied marker time. Targets in the future, data loss over 24 hours, elapsed recovery
over one hour, or any failed check fail the drill. Private PostgreSQL logs and a
`FAILED` marker stay in the disposable target for diagnosis; never upload those
logs or recovery material as public CI artifacts. Publish only the sanitized
successful `report`. Provider credentials may have rotated externally: expect
reconnect, never claim provider state rolled back. Enabling jobs/egress belongs to
a separately reviewed cutover; a drill never enables either.

## Daily owner check and monthly evidence

Daily, check timer/service result, the latest complete manifest/checksums, free
space, off-site copy, last verified full-backup time, PostgreSQL archiver failures
and the independently verified archive destination. Investigate missing/stale
status or failed markers immediately; check that maintenance did not leave ingress
blocked. Monthly, restore a recent logical set and a base plus a complete WAL
chain in isolation, recover the key from custody, run the two-tenant/decryption/
file/ledger/billing/uncertainty probes, and record the owner, date, sanitized reports,
RPO/RTO outcomes, chain coverage and any remediation. Never use customer data in
repository fixtures.

`$JEETA_RECOVERY_STATUS_DIR/backup-status.json` is atomically published using a
same-directory temporary file and rename **after verified completion**, as
`{"completed_at":"<RFC3339 UTC>"}` (well below the reader's 4 KiB limit).
A failed run preserves the prior marker. Create the shared status directory as root with a sticky bit: `install -d -o root -g jeeta -m 1770 /var/lib/jeeta/recovery-status`. Provision its parent `/var/lib/jeeta` as `root:jeeta` 0750 (the separate `files` child remains application-owned); point `JEETA_RECOVERY_STATUS_DIR` there.
Each new status inode is explicitly assigned `JEETA_STATUS_GROUP` (default `jeeta`)
and mode 0640 before publication; directory ACLs alone cannot make a 0600 temporary
file readable. Recovery-set files remain 0600. The application group receives no
write permission to the root-owned full-backup marker. The sticky directory permits
the application to create/replace its own WAL marker, but prevents it from unlinking
or replacing the backup marker. Do not chown this directory or the backup marker
to the application. Run the backup service as root.
The shell scripts never write `wal-status.json`. The T072 binary probe runs every
60 seconds when `JEETA_WAL_ARCHIVE_DIR` and `JEETA_RECOVERY_STATUS_DIR` are set.
It reads `pg_stat_archiver` and confirms a nonempty regular last-archived segment
in that absolute archive directory. A later/equal failure, missing segment,
invalid/future timestamp or query/write failure never advances the artifact.
Atomic JSON publication contains `archived_at` (PostgreSQL success time) and
`observed_at` (probe time), both RFC3339. `ops.health` immediately reports a failed
probe as degraded; disabled/unobserved is unknown even if an old marker exists.
The probe has a five-second timeout and is aborted on shutdown, within the existing
grace. Use local operator-owned storage; the application needs read access to the
archive and group write/traverse access to the root-owned sticky status directory.

Run `bash /opt/jeeta/current/scripts/tests/backup-restore.sh` in the source test
layout to execute the real scripts. It detects host PostgreSQL tools and uses a
private network namespace, or falls back to the local `postgres:16` image with
`--network none`. Unique disposable containers and a `mktemp` directory are cleaned
by traps; it never uses pre-existing containers/volumes. All application migrations
are applied. Additional synthetic probes and seeds live under
`scripts/tests/fixtures/recovery`; their scoped up/down pair is round-trip tested.
T072 adds `cargo test --locked -p jt_pg --test m4_restore` (SQL-only logical copies,
ordinary-role RLS, payment/entitlement/ledger preservation, restored unknown sends,
canary/schema and injected WAL state) and the `restore-drill` CI job. CI installs
matching PGDG PostgreSQL 16 server/client tools and requires the host-tools path.
Only fixed PASS lines are uploaded, never dumps, keys or private diagnostics.


## Provision and verify the sealed canary

Use the normal ordinary application role and an existing operator-selected
workspace. With protected environment variables `JEETA_DATABASE_URL`,
`JEETA_RECOVERY_WORKSPACE_ID` and `JEETA_SECRET_KEY` (64 hex characters), run
`jeeta recovery-canary-up` once before taking a recovery set. Alternatively supply
the key through `JEETA_MASTER_KEY_FILE`, a private regular file (0600, at most
128 bytes); this takes precedence over the environment key. These commands do not
load `.env` implicitly. Never pass a URL or key on argv.

The up operation reserves capability ID `3a58ab69-2e72-46b4-8a45-2e0c6b05512e`,
kind `recovery_canary`, reach `agent`, status `retired`. It refuses any existing
row instead of overwriting credentials. It seals the fixed domain-separated value
`jeeta-recovery-canary-v1` with the production workspace-derived AES-GCM key.
`jeeta recovery-canary-down` is the idempotent rollback, scoped to that workspace,
reserved ID, kind and retired status. Up/down/down/up is exercised in the drill.
Retain the canary for as long as the installation takes backups.

The protected canary hook exports `JEETA_DATABASE_URL` for the restored database's
**ordinary** role, using `JEETA_DRILL_SOCKET_DIR` for its private Unix socket and
that role's protected credentials, then executes `jeeta recovery-verify`.
Grant SELECT on restored public tables to that role in the integrity hook;
never use restoration superuser credentials for verification. The command emits
only `recovery: passed`, `database_failed`, `schema_failed`, `rls_failed` or
`canary_failed` categories and exits nonzero on refusal. The shell suppresses hook
output. File checksums and DB/file-reference checks remain the integrity hook's
responsibility; a successful key check alone cannot validate files.

The local Docker harness runs this host-built binary through a narrow file bridge
against the container's mounted Unix socket. A libseccomp filter kills every
non-Unix socket attempt; the database and restore scripts use `--network none`.
The host-tools path also uses a private network namespace, with the same binary
filter. Python 3 and libseccomp are harness prerequisites. The synthetic fixture's
file-reference and outbox assertions remain explicitly synthetic; real scheduler
uncertainty is covered by `m4_restore` on a separately copied PostgreSQL database.
