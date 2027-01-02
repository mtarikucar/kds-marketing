# Deployment, boot and shutdown

One `jeeta serve` process serves the panel, API, MCP, webhooks and scheduled jobs
against one PostgreSQL database. This runbook covers the deployment artefacts of
[M4 Task 8 and Q4–Q6](../superpowers/plans/2026-10-23-rust-m4-urunlestirme.md).
All examples are synthetic. Keep actual hosts, credentials, bank details,
recovery sets and change records in private operational storage.

Boot/shutdown contracts, release CI, metrics/status probes, operator reset and the
[backup/restore runbook](backup-restore.md) and scripts are implemented. CI builds
an artifact only; it does not publish or deploy it. **Production recovery readiness
still requires a successful logical/PITR drill on the owner's actual recovery set.**

## Build and distribution

Build a reviewed source revision from a clean packaging checkout with the
repository's pinned toolchain and lockfiles. From `rust/`:

```sh
python3 -m unittest discover -s scripts -p 'test_package_release.py'
python3 scripts/package-release.py /absolute/new/jeeta-release
```

Use the package-scoped production build. Whole-workspace test feature unification
can enable `jt_outbound/test-loopback`; such a binary must not be deployed.
The packager itself runs `cargo build --release --locked -p jeeta` with JSON
artifact metadata, `pnpm --dir panel install --frozen-lockfile`, and
`pnpm --dir panel build`. It requires the source revision to remain clean and
unchanged throughout, and refuses missing Cargo evidence or a linked
`jt_outbound` artifact with `test-loopback` enabled. It requires Cargo's default
`target/` directory. Extra untracked/ignored Rust or panel inputs, including Vite
dotenv files, are refused outside the expected build/cache directories. Ambient
`VITE_*` values and Rust cfg flags are excluded from the controlled build. Existing
build outputs alone are never accepted as provenance.
CI invokes this same entry point in `release-artifact` and supplies that binary
and panel to `rust-release-binary`, outside workspace feature unification.

Package `rust/target/release/jeeta`, the **contents** of `rust/panel/dist/`,
`rust/migrations/`, `rust/scripts/`, `rust/deploy/` and operation documents from
the same revision. From a clean committed checkout, assemble the candidate with
`python3 scripts/package-release.py /absolute/new/jeeta-release` from `rust/`.
The script takes source files from `git archive <recorded-revision>` (no untracked
or ignored source files) and records the toolchain. It rejects symlinks in the
binary path and all panel/migration/script/deploy/document inputs, including
roots and ancestors, before builds and copying. The **generated** panel inventory
must contain only `index.html`, `robots.txt`, `sitemap.xml`, the public pages
(`how-to-use/index.html`, `blog/index.html`, `blog/<name>/index.html`,
`blog/feed.xml`) and allowlisted JS/CSS, image, font or WASM assets.
Dotfiles (including `.env*`), PEM/key files, JSON/text/configuration files, source
maps and unknown asset types abort packaging. This includes ignored files that
Vite copies from `panel/public/`; a clean Git status is insufficient evidence for
those generated inputs. CI runs the Python regression suite before packaging.
CI uploads a tar archive to preserve executable permissions. Extract that archive
before validation. Install the complete release before moving `current`:

```text
/opt/jeeta/releases/<revision>/
  jeeta
  panel/index.html                 # plus matching built assets
  migrations/                      # every .up.sql and .down.sql pair
  scripts/
  deploy/
  docs/operations/
  manifest.json
  REVISION                         # source SHA consumed by backup/restore scripts
/opt/jeeta/current -> /opt/jeeta/releases/<revision>
```

The distribution manifest must record these fields, with values derived from
that package, never copied from another build:

| Field | Required content |
|---|---|
| `source_revision` | Full source commit SHA and clean source provenance |
| `binary_checksum` | SHA-256 of `jeeta` |
| `panel_checksum` | SHA-256 of a sorted per-file SHA-256 manifest of `panel/`; include that file manifest in the package |
| `migration_versions` | Ordered shipped sqlx versions, with checksums for the up/down files |
| `schema_version` | Recovery-compatible schema version for this binary, checked against the database's applied migration set |

The assembler records SHA-256 for binary and panel, and SHA-384 for migration
SQL (sqlx-compatible). `schema_version` is the highest forward migration version;
compatibility still requires checking the entire version/checksum set. The
manifest records `rustc`, Cargo, Node and pnpm versions. This is a reproducible
recipe and integrity inventory, not a claim of bit-identical builds across hosts.
Retain the prior complete release and its matching recovery set. A retained
binary alone does not make schema rollback safe.

## Database, directories and secret custody

Provision an ordinary schema-owning application role with `LOGIN NOSUPERUSER
NOBYPASSRLS`. It needs permission to apply the packaged migrations, but must not
bypass tenant RLS. Confirm its attributes before first start; boot rejects either
superuser or BYPASSRLS. Keep privileged backup/restore access in a **separate**
protected libpq service/passfile, outside the application environment. Restore
must re-establish ordinary application ownership and ENABLE/FORCE RLS.

Create the `jeeta` system user and group without interactive login. Provision:

| Path | Ownership / permissions / purpose |
|---|---|
| `/opt/jeeta/releases` and each release | `root:root`; directories 0755, binary/scripts 0755, ordinary assets 0644; service cannot modify release content |
| `/opt/jeeta/current` | Root-managed symlink to one complete release |
| `/etc/jeeta` | `root:root` 0700 |
| `/etc/jeeta/jeeta.env` | `root:root` **0600**, including `JEETA_SECRET_KEY`; systemd reads it before switching to `jeeta` |
| `/var/lib/jeeta` | `root:jeeta` 0750; service working directory; root ownership protects the status-directory entry |
| `/var/lib/jeeta/files` | `jeeta:jeeta` 0700; persistent FileStore, included in backups |
| `/var/lib/jeeta/recovery-status` | `root:jeeta` 1770 (sticky); root publishes backup marker 0640, service publishes its WAL marker; see backup/restore runbook |
| `/var/backups/jeeta/{logical,base,wal}` | Separate protected mounted storage, managed by the recovery account; outside the app's writable tree |

Use the [environment template](../../rust/deploy/jeeta.env.example) as an inventory,
then fill required values privately. Blank values are placeholders. A copied
blank template will fail startup. It is a systemd `EnvironmentFile`, with no
`export`, command substitution or shell variable expansion. Quote literal values
containing spaces appropriately. Do not print or source the file for diagnostics.
Do not leave `.env` or `rust/.env` under the service working directory: the binary
loads these as fallbacks and they can introduce unintended configuration.

`JEETA_SECRET_KEY` is exactly 64 hex characters / 32 bytes. Generate it using a
secure random source during initial provisioning and deliver it without terminal
output, shell tracing, command-line secret arguments or repository storage. The
owner keeps a separate recovery copy of the **same key** in their password
manager. Restrict the containing environment file to root, mode 0600, including
all temporary editing copies. Losing the key makes sealed credentials
unrecoverable even with a healthy database dump. Generating a new key during
restore is not recovery; master-key rotation is outside this procedure.

Production values (set in the private environment file):

```ini
JEETA_BIND=127.0.0.1:8080
JEETA_FILES_DIR=/var/lib/jeeta/files
JEETA_PANEL_DIR=/opt/jeeta/current/panel
JEETA_COOKIE_SECURE=true
JEETA_ALLOWED_HOSTS=<public-host>
JEETA_PUBLIC_BASE_URL=https://<public-host>
# OAuth clients: leave JEETA_OAUTH_CLIENT_HOSTS and JEETA_OAUTH_CLIENT_IDS unset (any MCP client)
JEETA_LOG_FORMAT=json
JEETA_LOG=info,rmcp=warn
JEETA_JOBS_ENABLED=true
```

Replace `<public-host>` with the intended authority. `JEETA_ALLOWED_HOSTS` is a
comma-separated list of host authorities (optional numeric port), whereas
`JEETA_PUBLIC_BASE_URL` is an origin without path, query, user or fragment.
[Config](../../rust/bin/jeeta/src/config.rs) requires the origin for provider
apps; [boot](../../rust/bin/jeeta/src/serve.rs) also requires it for file transport
even without an app. FileStore boot requires an existing absolute private
directory with no symlink components and a public HTTPS origin. Keep the directory inside the unit's
`ReadWritePaths=/var/lib/jeeta`.

The public origin is also the issuer of the MCP endpoint's OAuth authorization server
([`usecases::mcp_oauth`](../../rust/crates/jt_app/src/usecases/mcp_oauth.rs)): the discovery
documents, the authorization and token endpoints and every `resource_metadata` challenge are
built from it, never from the request's `Host`. Without it there is no OAuth: the documents
answer `404` and API keys keep working.

Which OAuth clients may ask:

- By default (both variables below unset), any MCP client (Claude, Codex, Cursor, …) whose
  `client_id` is an `https` document URL with a path on a public host name (no IP address, port,
  user information, query or fragment). Nothing is configured per client; the consent page shows
  the person the client's verified host next to the name it claims.
- `JEETA_OAUTH_CLIENT_HOSTS` (optional restriction): public host names, comma-separated; only
  document URLs on them are accepted, and only they are fetched from.
- `JEETA_OAUTH_CLIENT_IDS` (optional, tighter restriction): the exact `client_id` URLs,
  comma-separated (`https`, no user information, port, query or fragment; anything else stops the
  start). When set, only these are clients, nothing else is ever fetched, and
  `JEETA_OAUTH_CLIENT_HOSTS` is not used.

Either way a client's Client ID Metadata Document is fetched through an egress client of its own
that reaches public host names only (or only the restricted hosts), through the DNS guard that
drops every address that is not public (16 KiB at most, 5 s, no redirect, 30 fetches of new
documents a minute; refreshing one already held is not counted) and must declare only redirect URIs that are
`https` on its own host, or loopback. Valid documents are kept in memory for 5 minutes and stand in
for 24 hours when their host cannot be reached; a client definitely refused (a 4xx, or a document
that is not valid) is remembered for a minute and logged once with its host and path, while a host
that cannot be reached is never remembered as a refusal. The outbound firewall
must let the server reach clients' document hosts on 443.

The OAuth endpoints are rate limited per caller address. Behind Cloudflare and the host's Nginx
the application sees every connection from loopback, so it takes the caller from Cloudflare's
`CF-Connecting-IP` header, and only when the connection comes from this machine. A caller that
reaches Nginx directly could write any address there, so Nginx sets the header itself: its
`real_ip` module believes `CF-Connecting-IP` only from Cloudflare's published ranges
(<https://www.cloudflare.com/ips>) and forwards the address it settled on. Production includes
this snippet at server level, beside the other `proxy_set_header` lines, in every site that
proxies to the application (`/etc/nginx/snippets/jeeta-cloudflare-realip.conf`; refresh the ranges
when Cloudflare changes them). Nginx gives a `location` the server's `proxy_set_header` lines only
when the location sets none of its own: a location that sets any must include the snippet's last
line again, or a direct caller's header passes through there.

```nginx
set_real_ip_from 173.245.48.0/20;   # one line per range Cloudflare publishes, IPv4 and IPv6
real_ip_header CF-Connecting-IP;
proxy_set_header CF-Connecting-IP $remote_addr;
```

## TLS proxy and integrated request limits

Terminate TLS at the reverse proxy and forward to `127.0.0.1:8080`. Route panel
assets and fallback pages, `/api/`, `/mcp` (and every workspace's own `/mcp/w/<slug>`, and agents' upload links
`/mcp/upload/<token>`), the site line `/s/<token>`,
`/.well-known/` (the OAuth discovery documents), `/oauth/authorize`, `/oauth/token`,
webhook paths and signed `/files/` transport to the **same release**; a proxy or CDN rule that
answers `/.well-known/` itself, caches it, or sends it to a static site breaks Claude's
connector sign-in. Preserve the intended public `Host` (including
port when configured), request method, path, raw query, body, cookies, bearer
headers and webhook signature headers. Restrict accepted public hosts at the
proxy; do not replace the host with the upstream loopback address. Keep upstream
HTTP unreachable externally. Forward `X-Requested-With` for panel requests;
proxying must not bypass the application's CSRF checks. Avoid logging raw
webhook/file URLs, query strings or credentials at the proxy.

The integrated sources define the following limits:

| Route / transport | Body limit and source |
|---|---|
| `POST /api/studio/files`, `POST /api/studio/slots/{slot_id}/piece` | **280,000,000 bytes**, explicit `DefaultBodyLimit` in [panel router](../../rust/crates/adapters/jt_panel_http/src/lib.rs) |
| `POST /api/studio/files/stream` | Streamed, never buffered whole: the stored file's own limit by its type, **200,000,000 bytes** for an MP4 or QuickTime video (`VIDEO_LIMIT`), 25,000,000 for an image, 20,000,000 for a PDF (`jt_app::usecases::materials::files`); a declared `Content-Length` over it is refused before the body is read, a body idle for 60 s is refused (`STREAM_IDLE`), and so is one slower than 16 KiB/s on average after its first two minutes (`STREAM_RATE_FLOOR`) and a request past 30 minutes (`STREAM_DEADLINE`); at most 4 such requests of a workspace (32 in all, 2 of one person) are read at once, the next waiting up to 10 s for a turn (`UploadKind::Stream`). Behind Cloudflare a file over 100 MB goes **in parts**: each request carries `Content-Range: bytes a-b/total` and a body of at most **50,000,000 bytes** (`PART_LIMIT`; the panel sends about 32 MB), appended to one staged file per upload in the tenant's directory (`.{upload}.part`) and linked as the file by the last part; at most 5 open uploads per person and 10 per workspace (counted under a lock, so they hold under requests at once), one given up (`DELETE` on the same path with its request key) removed at once, and one idle for 24 hours (`STAGE_TTL`) removed by the next upload or the daily file cleanup job, so within 48 hours. Size the files directory for a workspace's open uploads besides its files (up to 10 × 200 MB), and for a whole file streamed in one request twice its size while it is committed (it is copied once behind its header) |
| Other panel API body extractors | Axum's default **2,097,152 bytes (2 MiB)**; the panel router does not override it globally |
| `/mcp` | **280,000,000 bytes**, `with_max_request_body_bytes` in [MCP HTTP service](../../rust/crates/adapters/jt_mcp/src/http.rs) |
| `PUT /mcp/upload/{token}` (an agent's upload link) | Streamed into memory and bounded by its use case: the stored file's own limit by its type (25,000,000 bytes for an image, 20,000,000 for a PDF), never more than **99,614,720 bytes (95 MiB)** (`LINK_LIMIT`, under Cloudflare's 100 MB edge limit; a larger video goes by `source_url`); a declared `Content-Length` over it is refused before the body is read, and the body is read with the streamed upload's idle, rate and deadline bounds while it holds one of the workspace's stream turns ([`upload_links`](../../rust/crates/jt_app/src/usecases/materials/upload_links.rs)). It sits under `/mcp` so the proxy's `/mcp` location (its body ceiling, no request buffering) covers it |
| Meta webhooks | **3,145,728 bytes (3 MiB)**, `META_BODY_LIMIT` in [webhook router](../../rust/crates/adapters/jt_webhook/src/lib.rs) |
| NetGSM webhooks | **262,144 bytes (256 KiB)**, `NETGSM_BODY_LIMIT` in the same router |
| `POST /api/devices/bridge/results` | **2,097,152 bytes (2 MiB)**, `MAX_RESULTS_BODY_BYTES` (`jt_device_protocol`) as an explicit `DefaultBodyLimit` in the panel router |
| `POST /api/devices/bridge/files` | Streamed, never buffered whole: **99,614,720 bytes (95 MiB)** for a pulled file (`DEVICE_FILE_LIMIT`, `jt_app::usecases::files`), 25,000,000 bytes for a screenshot (`IMAGE_LIMIT`); a body idle for 30 s is refused; each workspace uploads two screenshots and two pulled files at a time, and an upload that waits 10 s for its turn is answered `503` ([`devices::uploads`](../../rust/crates/jt_app/src/usecases/devices/uploads.rs)) |

Configure route-specific proxy body ceilings to preserve these limits; do not
apply a small global ceiling that breaks the supported upload/MCP payloads.
jeetagrowth.com and staging are behind Cloudflare: on the Free and Pro plans
Cloudflare refuses a request body over 100 MB at the edge (`413`), before the
server sees it. The device bridge's file uploads are held to 95 MiB for that
reason (the bridge program refuses a larger one before sending it); its
`push_file` downloads stay at up to 256 MiB, since Cloudflare does not cap a
proxied download's size that way. The studio and MCP limits above are larger
than Cloudflare passes on those plans. jeetagrowth.com is behind Cloudflare too:
a 105 MB POST to `/api/studio/files/stream` was refused by Cloudflare's own
`413` page (2026-11-29), which is why that route takes a large file in parts.
These are transport limits; individual use cases can reject smaller invalid
payloads. Preserve signed webhook bytes without transformation. Allow streaming
MCP responses and disable response buffering for `/mcp`.

There is **no explicit request timeout layer in `jt_panel_http` or the combined
HTTP router**. Do not interpret the shutdown drain as a per-request timeout.
The locked rmcp 3.6.0 transport used by `StreamableHttpServerConfig::default()`
sets SSE keep-alive to **15 seconds** and SSE retry to **3 seconds**; neither is a
request deadline. Set proxy stream idle timeout above the keep-alive interval
and validate uploads and long-running tool calls on the packaged candidate.
Record the actual proxy connect/read/write timeout configuration in the private
release record; this repository currently specifies no universal numeric proxy
request timeout. Preserve connector-specific timeouts and egress policy.

## Service and journal installation

After provisioning the directories and protected environment, install the
[unit](../../rust/deploy/jeeta.service) and [journal drop-in](../../rust/deploy/journald-jeeta.conf)
on the target host as root:

```sh
install -m 0644 /opt/jeeta/current/deploy/jeeta.service /etc/systemd/system/jeeta.service
install -d -m 0755 /etc/systemd/journald.conf.d
install -m 0644 /opt/jeeta/current/deploy/journald-jeeta.conf /etc/systemd/journald.conf.d/jeeta.conf
systemd-analyze verify --man=no /etc/systemd/system/jeeta.service
systemctl daemon-reload
systemctl restart systemd-journald
journalctl --flush
systemctl enable --now jeeta.service
```

`Storage=persistent`, `MaxRetentionSec=30day`, `SystemMaxUse=1G` are **host-wide**
journald settings, not a per-service quota. Review other host drop-ins and their
precedence, confirm persistent journal storage and inspect actual disk usage.
`systemd-analyze verify` validates service units; a `journald.conf` drop-in is
not a unit and cannot be validated by passing it to that command. Inspect merged
settings with `systemd-analyze cat-config systemd/journald.conf`, then check
journald's own startup diagnostics on the target. A staging unit verification
does not prove user provisioning, filesystem permissions, DB access or boot.

The service runs as `jeeta`, with mode mask 0077, no new privileges, private tmp,
protected home and strict read-only system paths except `/var/lib/jeeta`.
It restarts on failure after 5 seconds. Confirm the service stays healthy;
`Type=simple` being active alone is not proof that startup/migrations succeeded.
Validate panel assets, authenticated API/MCP and synthetic webhook handling,
and confirm one scheduler owner. `/healthz` is liveness, `/readyz` checks readiness;
`/metrics` requires the bearer secret in `JEETA_METRICS_TOKEN`. Keep metrics access
restricted at the proxy and do not record its authorization header.

Every error report, slow read and `mcp.tool_call` ledger entry (`owner_module`) names the module whose
work it is (`jt_app::gate::module_of`; `jeeta` for what is no module's), and
`jeeta_module_{calls,refused,broken}_total` and `jeeta_module_duration_seconds_sum` count each module
since the process started (a call that may wait on purpose adds no seconds; an outside provider that
does not answer counts as refused, not broken). A request that panics is reported by its place in the
code only, without a module. An error report's release is the commit it was built from.
**Shares and limits.** At most `MODULE_SHARE` (5) works of one module may have a database transaction
open at once, of the pool's `MAX_CONNECTIONS` (16). The next one waits up to 20 seconds, then answers
`UPSTREAM_UNAVAILABLE` with `reason: module_busy`; one that has begun goes on instead, since it may
have sent something already. `jeeta_module_share_waits_total` and `jeeta_module_share_turned_away_total`
count both per module: a module whose count grows is the one to look at.

A scheduled run that takes longer than `Job::time_limit` (15 or 45 minutes, two hours for posting) is
stopped, reported as an error naming its module, and started again at its next tick.

A host that leaves five calls in a row unanswered over at least 10 seconds (no connection, no answer in
time, 502 to 504) rests for 30 seconds: calls to it are refused at once with nothing sent, then one trial
decides. Agents' wake addresses never rest, and mailbox lines (IMAP, SMTP) have only their own time limits.

A Cloudflare Worker ([cloud/uptime](../../rust/cloud/uptime/README.md)) asks `/readyz` from outside every
five minutes; after three minutes without an answer it tells Sentry, which mails the owner.

## Boot, operator setup and recovery

After config validation, [serve.rs](../../rust/bin/jeeta/src/serve.rs) orders boot:

1. Reject a binary compiled with test-loopback egress enabled.
2. Connect to PostgreSQL; reject a superuser/BYPASSRLS application role.
3. Refuse unknown/dirty migration versions or changed applied checksums, then
   apply pending sqlx **up** migrations. Concurrent migrators serialize via sqlx
   locking. A failure aborts before listening or starting jobs.
4. Construct adapters, FileStore and egress; rebuild allowed tenant hosts.
5. Bootstrap the operator if configured, or perform the explicit sole-operator
   reset when `JEETA_PLATFORM_BOOTSTRAP_RESET=1`. Recovery commits before binding.
6. Bind HTTP, then start jobs when enabled.

Fatal runtime startup errors deliberately use a generic redacted diagnostic;
absence of a detailed SQL error does not mean boot succeeded.
There is no automatic down migration or destructive fallback. The boot process
rejects a newer schema before serve binds or starts jobs. For isolated recovery,
`jeeta recovery-verify` requires the exact embedded applied set without migrating.
Stdio does not migrate; perform recovery verification before starting it.

For first setup, set `JEETA_PLATFORM_BOOTSTRAP_EMAIL` and
`JEETA_PLATFORM_BOOTSTRAP_PASSWORD` together in the protected environment. Use a
valid operator email and password of at least **12 characters**, as enforced by
[platform bootstrap](../../rust/crates/jt_app/src/usecases/platform.rs). Start
once, confirm successful operator login, stop, remove both values, and restart.
Existing operators prevent ordinary bootstrap from replacing their passwords.
Confirm login again after removal. Operator identity is separate from tenant
membership and does not grant access to tenant message bodies or credentials.

Q4 recovery procedure (details in [operator-access.md](operator-access.md)):

1. Prefer another authenticated operator's password-reset action when available.
2. For sole-operator recovery, stop the service and verify it is stopped. In the
   protected environment set the existing operator email, a new password of at
   least 12 characters, and `JEETA_PLATFORM_BOOTSTRAP_RESET=1`.
3. Start once. Reset must require exactly one matching-email operator, update its
   password hash and revoke all its sessions atomically. Zero/multiple operators
   or a mismatched email must abort boot. Do not edit SQL to bypass recovery.
4. Confirm recovery, stop, remove **all three** bootstrap variables and restart.
   Confirm the new login succeeds and old sessions/password fail. Keep passwords
   and hashes out of the operational record.

Only `1` enables reset; `0` or an absent flag uses ordinary bootstrap. Other
values are refused. Missing credentials and passwords shorter than 12 characters
are refused before connecting. Login serializes with reset so in-flight old-password
logins cannot leave a surviving session. A later boot failure does not undo an
already committed recovery.
`JEETA_METRICS_TOKEN` is required for serve. `JEETA_RECOVERY_STATUS_DIR` optionally
names the absolute directory containing `backup-status.json` and `wal-status.json`;
missing artifacts yield unknown freshness (see README Task 5).
`JEETA_WAL_ARCHIVE_DIR` optionally names the absolute archive path and requires
`JEETA_RECOVERY_STATUS_DIR`; the process checks confirmed PostgreSQL archiver
success every 60 seconds. Provide read access to archive evidence while keeping
backup storage outside the app's writable tree. Jobs disabled does not disable
this local/database health probe or initiate provider traffic.

## Shutdown and stdio clients

SIGTERM/SIGINT stops new connections and job scheduling. The HTTP drain is
**10 seconds** (`DRAIN_TIMEOUT` in [serve.rs](../../rust/bin/jeeta/src/serve.rs));
then scheduled runs receive up to **30 seconds** (`SHUTDOWN_GRACE` in
[scheduler.rs](../../rust/bin/jeeta/src/scheduler.rs)) before abortion. Thus
**10 + 30 < TimeoutStopSec=60s**, leaving room for cleanup. In-flight provider
writes with an unknown outcome must not be blindly retried after restart.

[`jeeta mcp-stdio`](../../rust/bin/jeeta/src/stdio.rs) does **not** migrate, start
jobs or serve HTTP. It needs a compatible, already migrated database and the
same production role/egress checks and required configuration. Supply
`JEETA_STDIO_API_KEY` only in the protected stdio client environment, never in
the service env file or browser configuration. Authentication happens at process
startup: **restart every affected stdio process after key revocation or issuer
demotion**. Do not promise immediate revocation within an existing process.

## Upgrade and rollback

1. Record installed revision/schema, proposed revision, checksums and migration
   compatibility. Build and validate the complete candidate in staging.
2. Fence ingress and external writers, stop the single application and relevant
   stdio clients, and take a verified DB + FileStore + key recovery set **first**.
   Preserve all current runtime data. Task 9 recovery prerequisites below apply.
3. Check the target DB's applied versions/checksums against the candidate's
   manifest and reviewed migration compatibility before it can auto-migrate.
   Install the complete release, then atomically replace the root-managed
   `current` symlink on the same filesystem.
4. Start once, inspect boot/migration results and validate panel/API/MCP/webhooks
   and jobs using synthetic checks. Record the outcome without secrets.
5. If the candidate fails, stop/fence it and preserve new DB/files and uncertain
   external-write evidence. **Never run an old binary on a newer schema.** A
   symlink-only rollback is allowed only when the DB still matches the prior
   release's schema. Otherwise use its matching verified recovery set in an
   isolated target and an owner-reviewed cutover with reconciliation of all
   newer data. Never automatically run downs or overwrite newer runtime data.

For the v1 transition, additionally follow [v1 cutover](v1-cutover.md); restarting
an older sender without fencing the new sender can duplicate external writes.

### Release note: Content studio 0059 (going back to the release before it)

The release carrying `0059_content_studio_redaction` (the studio's agent tools) cannot be replaced
by the release before it by switching `current` alone: that release's migrator refuses a database
holding a migration it does not know (`VersionMissing`) and does not start. To go back, after
step 5's fence and recovery set, and only with the owner's review:

1. Check that no stored edit document is larger than 0058's bound:
   `select count(*) from studio_edits where octet_length(data::text) > 262144` is 0. Otherwise
   export `studio_edits` first and decide with the owner: the down refuses such a document.
2. As the schema owner, in one transaction: run `rust/migrations/0059_content_studio_redaction.down.sql`,
   then `delete from _sqlx_migrations where version = 59`. A refusal rolls both back.
3. Switch `current` to the release before and start it once; its migrator sees 58 applied.

The studio's tables (0058) stay with what the agents wrote; the release before reads none of it.

### Release note: WhatsApp user ids 0060 (going back to the release before it)

`0060_whatsapp_user_erasure` replaces two functions and changes no table and no row:
`inbox_event_person` also finds a person by a WhatsApp business-scoped user id, and
`inbox_mask_personal` also masks it. The release also stores a new identity kind,
`whatsapp_user`, within minutes of the deploy: every consumed WhatsApp message carrying a user id
beside its number adds one. The release before does not know the kind and cannot read such a
row: it fails on those people when it consumes their messages, answers them, shows them, merges
them and erases them. Its migrator also refuses a database holding 0060 (`VersionMissing`).

To go back, after step 5's fence and recovery set, and only with the owner's review, run this
with `psql` as the schema owner from a checkout of this release (the `\i` path is the
repository's), in one transaction. The 0060 down refuses to run while a `whatsapp_user` row is
stored, so the order matters: first every reference to those rows, then the rows, then the down,
then the version.

```sql
begin;
select set_config('app.platform', 'on', true);
lock table identities in share row exclusive mode;
create temporary table gone on commit drop as
    select id, workspace_id from identities where channel = 'whatsapp_user';
-- The two foreign keys to identities: a message's sender and a conversation's latest sender.
update messages m set sender_identity_id = null from gone g
    where m.workspace_id = g.workspace_id and m.sender_identity_id = g.id;
update conversations c set last_inbound_identity_id = null from gone g
    where c.workspace_id = g.workspace_id and c.last_inbound_identity_id = g.id;
-- A merge's record of the identities it moved, which its undo puts back by id.
update merges m set moved_snapshot = jsonb_set(m.moved_snapshot, '{identities}', coalesce(
        (select jsonb_agg(e) from jsonb_array_elements(m.moved_snapshot->'identities') e
         where not exists (select 1 from gone g
                           where g.workspace_id = m.workspace_id and g.id::text = e->>'id')),
        '[]'::jsonb))
    where jsonb_typeof(m.moved_snapshot->'identities') = 'array'
      and exists (select 1 from jsonb_array_elements(m.moved_snapshot->'identities') e
                  join gone g on g.workspace_id = m.workspace_id and g.id::text = e->>'id');
delete from identities i using gone g where i.workspace_id = g.workspace_id and i.id = g.id;
\i rust/migrations/0060_whatsapp_user_erasure.down.sql
delete from _sqlx_migrations where version = 60;
commit;
```

A refusal or any error rolls all of it back. Then switch `current` to the release before and
start it once; its migrator sees 59 applied.

What is lost is the link between a person and their WhatsApp user id:

- A person known by both their number and their id keeps the number. Their messages that came
  by id keep their text but no longer name a sender, and replies go to the number again (the
  release before sends to numbers only).
- A person known only by their id is left with no identity. The release before shows them under
  their name, or as a WhatsApp contact ("WhatsApp kişisi") without one, and refuses to answer them
  (`reply_recipient_unavailable`). Their next message without a number fails on every sweep
  again, as it did before 0060. A message from them with a number makes a new person by that
  number, not linked to the old one.
- Erasure in the release before cannot find their messages that came by id only. Erase anyone
  who asked to be erased before going back.
- Erasure tombstones of the kind stay (`erased_identities`); the release before never reads
  them.

### Release note: chat files 0061 (going back to the release before it)

`0061_chat_files_every_channel` widens `message_media`: the kinds `audio` and `video`, a file found
by the address its inbound event names (`locator` `event`, Instagram and Messenger), and the
provider's echo of a file the business sent (outbound, from the provider); and the release keeps
a GIF (a WhatsApp sticker or photo among them) as an image. The release before reads none of
these rows (it fails on a page that shows one), and its migrator refuses a database
holding 0061 (`VersionMissing`).

To go back, after step 5's fence and recovery set, and only with the owner's review, as the
schema owner from a checkout of this release, in one transaction:

```sql
begin;
\i rust/migrations/0061_chat_files_every_channel.down.sql
delete from _sqlx_migrations where version = 61;
commit;
```

Then switch `current` to the release before and start it once; its migrator sees 60 applied.

What is lost: the rows of those files (the down deletes them). Their messages keep their text
(`[audio]`, `[video]`, `[sticker]`, `[image]`, `[story mention]`, ...), which the release before
shows as text with no file; their kept bytes go with the file store's daily sweep of files no row
keeps, a day later at most. The other images and the documents of WhatsApp customers stay as they
were.

### Release note: inbox by creation 0113 (going back to the release before it)

`0113_conversations_by_creation` adds one index on `conversations` and changes no row. The release before
refuses a database holding the migration (`VersionMissing`).

To go back, after step 5's fence and recovery set, as the schema owner from a checkout of this
release, in one transaction:

```sql
begin;
\i rust/migrations/0113_conversations_by_creation.down.sql
delete from _sqlx_migrations where version = 113;
commit;
```

Then switch `current` to the release before and start it once; its migrator sees 112 applied. Nothing is
lost: a large inbox is only read more slowly.

### Release note: module inspections 0112 (going back to the release before it)

`0112_module_inspections` adds one column to `module_offer_versions`: what the automatic inspection
found in an offered module. The release before refuses a database holding the migration
(`VersionMissing`).

To go back, after step 5's fence and recovery set, as the schema owner from a checkout of this
release, in one transaction:

```sql
begin;
\i rust/migrations/0112_module_inspections.down.sql
delete from _sqlx_migrations where version = 112;
commit;
```

Then switch `current` to the release before and start it once; its migrator sees 111 applied. What is
lost: what the inspections found. They run again by themselves after the next upgrade.

### Release note: own fields 0111 (going back to the release before it)

`0111_own_fields` adds two tables, the fields a business added to the modules' records and what the
records say in them, and a trigger on those records that deletes what a deleted one said. The
release before refuses a database holding the migration (`VersionMissing`).

To go back, after step 5's fence and recovery set, as the schema owner from a checkout of this
release, in one transaction:

```sql
begin;
\i rust/migrations/0111_own_fields.down.sql
delete from _sqlx_migrations where version = 111;
commit;
```

Then switch `current` to the release before and start it once; its migrator sees 110 applied. What is
lost: every such field and its values. Write them down first if there are any:
`select * from module_fields` and `select * from module_field_values`.

### Release note: module copies 0110 (going back to the release before it)

`0110_module_copies` adds four columns to `workspaces` and the policies and the function that let a
module's further installation, a workspace under the business's, read the business's people and keys.
`capabilities` gets one column and an index that keep an outside account live once in a business.
The release before refuses a database holding the migration (`VersionMissing`).

To go back, after step 5's fence and recovery set, as the schema owner from a checkout of this
release, in one transaction:

```sql
begin;
\i rust/migrations/0110_module_copies.down.sql
delete from _sqlx_migrations where version = 110;
commit;
```

Then switch `current` to the release before and start it once; its migrator sees 109 applied. What is
lost: which business each copy of a module belongs to. The copies and their records stay, each as a
suspended workspace nobody is a member of, and nothing runs in them; coming forward again does not
tie them back. Write the columns down first if there are copies:
`select id, parent_id, module_id from workspaces where parent_id is not null`.

### Release note: held modules 0109 (going back to the release before it)

`0109_module_holds` adds one table, the modules the showcase's reviewer keeps at an earlier version.
The release before refuses a database holding the migration (`VersionMissing`).

To go back, after step 5's fence and recovery set, as the schema owner from a checkout of this
release, in one transaction:

```sql
begin;
\i rust/migrations/0109_module_holds.down.sql
delete from _sqlx_migrations where version = 109;
commit;
```

Then switch `current` to the release before and start it once; its migrator sees 108 applied. What is
lost: which modules were held back and why, and, as the release before rewrites a business's module
list, the version a business itself chose to stay at: it is at the newest after coming forward. Before going back at all, hold the one module that
causes trouble at its earlier version (`modules.version_hold`): the others stay as they are.

### Release note: kept modules 0108 (going back to the release before it)

`0108_module_snapshots` adds one table, the modules as they stood at a moment. The release before
refuses a database holding the migration (`VersionMissing`).

To go back, after step 5's fence and recovery set, as the schema owner from a checkout of this
release, in one transaction:

```sql
begin;
\i rust/migrations/0108_module_snapshots.down.sql
delete from _sqlx_migrations where version = 108;
commit;
```

Then switch `current` to the release before and start it once; its migrator sees 107 applied. What is
lost: the kept states. The modules' records stay as they are.

### Release note: read indexes 0107 (going back to the release before it)

`0107_read_indexes` adds twelve indexes and changes no row. The release before refuses a database
holding the migration (`VersionMissing`).

To go back, after step 5's fence and recovery set, as the schema owner from a checkout of this
release, in one transaction:

```sql
begin;
\i rust/migrations/0107_read_indexes.down.sql
delete from _sqlx_migrations where version = 107;
commit;
```

Then switch `current` to the release before and start it once; its migrator sees 106 applied.
Nothing is lost: lists only read more slowly.

### Release note: sellers the reviewer knows 0106 (going back to the release before it)

`0106_seller_checks` adds one table, whose identity the store's reviewer checked. The release before
refuses a database holding the migration (`VersionMissing`).

To go back, after step 5's fence and recovery set, as the schema owner from a checkout of this
release, in one transaction:

```sql
begin;
\i rust/migrations/0106_seller_checks.down.sql
delete from _sqlx_migrations where version = 106;
commit;
```

Then switch `current` to the release before and start it once; its migrator sees 105 applied. The
checks are gone; the reviewer gives them again after going forward.

### Release note: end of records 0105 (going back to the release before it)

`0105_records_end` adds one column, since when a module from the store is not in use. The release before
refuses a database holding the migration (`VersionMissing`).

To go back, after step 5's fence and recovery set, as the schema owner from a checkout of this
release, in one transaction:

```sql
begin;
\i rust/migrations/0105_records_end.down.sql
delete from _sqlx_migrations where version = 105;
commit;
```

Then switch `current` to the release before and start it once; its migrator sees 104 applied. No
records of modules that are gone are deleted until the newer release runs again; their 30 days then
begin anew.

### Release note: kept versions 0104 (going back to the release before it)

`0104_kept_versions` adds one column, whether a business keeps the version of a store module it has.
The release before refuses a database holding the migration (`VersionMissing`).

To go back, after step 5's fence and recovery set, as the schema owner from a checkout of this
release, in one transaction:

```sql
begin;
\i rust/migrations/0104_kept_versions.down.sql
delete from _sqlx_migrations where version = 104;
commit;
```

Then switch `current` to the release before and start it once; its migrator sees 103 applied. Which
versions were kept is lost; the release before brings no version by itself.

### Release note: stopped versions 0103 (going back to the release before it)

`0103_module_stops` adds one table, the versions of store modules that run nowhere any more and why.
The release before refuses a database holding the migration (`VersionMissing`).

To go back, after step 5's fence and recovery set, as the schema owner from a checkout of this
release, in one transaction:

```sql
begin;
\i rust/migrations/0103_module_stops.down.sql
delete from _sqlx_migrations where version = 103;
commit;
```

Then switch `current` to the release before and start it once; its migrator sees 102 applied. What
was stopped runs again; read the table first and close those modules by hand where they must not.

### Release note: English labels 0102 (going back to the release before it)

`0102_english_labels` renames the labels Jeeta itself had written in the workspaces (system roles,
ready lost reasons, knowledge cards, the general ad budget, ready sale stages) and leaves every label
a business changed. The release before refuses a database holding the migration (`VersionMissing`).

To go back, after step 5's fence and recovery set, as the schema owner from a checkout of this
release, in one transaction:

```sql
begin;
\i rust/migrations/0102_english_labels.down.sql
delete from _sqlx_migrations where version = 102;
commit;
```

Then switch `current` to the release before and start it once; its migrator sees 101 applied. The old
labels are back; nothing is lost.

### Release note: services 0101 (going back to the release before it)

`0101_service_calls` adds one table, the questions asked of the workspaces' services and what became
of them. The release before refuses a database holding the migration (`VersionMissing`).

To go back, after step 5's fence and recovery set, as the schema owner from a checkout of this
release, in one transaction:

```sql
begin;
\i rust/migrations/0101_service_calls.down.sql
delete from _sqlx_migrations where version = 101;
commit;
```

Then switch `current` to the release before and start it once; its migrator sees 100 applied. The
calls are lost, open ones too; whoever asked asks again by hand.

### Release note: module sales 0100 (going back to the release before it)

`0100_module_sales` adds two tables, who is paid for what a business sells and the orders of the
modules with a price, and the trial's end on who took what. The release before refuses a database
holding the migration (`VersionMissing`).

To go back, after step 5's fence and recovery set, as the schema owner from a checkout of this
release, in one transaction:

```sql
begin;
\i rust/migrations/0100_module_sales.down.sql
delete from _sqlx_migrations where version = 100;
commit;
```

Then switch `current` to the release before and start it once; its migrator sees 99 applied. The
orders are lost: first note the paid ones whose share has not reached the seller, and settle them in
PayTR's own panel. A module on trial stays installed.

### Release note: showcase 0099 (going back to the release before it)

`0099_showcase` adds the four tables of the modules businesses offer one another: the offers, their
versions, the quotes and who took what. The release before does not read them, but it refuses a
database holding the migration (`VersionMissing`).

To go back, after step 5's fence and recovery set, as the schema owner from a checkout of this
release, in one transaction:

```sql
begin;
\i rust/migrations/0099_showcase.down.sql
delete from _sqlx_migrations where version = 99;
commit;
```

Then switch `current` to the release before and start it once; its migrator sees 98 applied. The
offers and the quotes are lost; a module a business took stays installed there, as its own.

### Release note: a person's yes 0098 (going back to the release before it)

`0098_person_relay` gives every role `person.relay`, by which an agent carries out a step only a
person may take, with that person's own yes. No table changes. The release before skips the key it does not know, and refuses a database holding the migration
(`VersionMissing`).

To go back, after step 5's fence and recovery set, as the schema owner from a checkout of this
release, in one transaction:

```sql
begin;
\i rust/migrations/0098_person_relay.down.sql
delete from _sqlx_migrations where version = 98;
commit;
```

Then switch `current` to the release before and start it once; its migrator sees 97 applied. Nothing
is lost: what was decided through an agent stays decided, and stays in the ledger.

### Release note: brand logo 0097 (going back to the release before it)

`0097_brand_logo` lets the business's own logo be stored as a real genel material that no person
freed. It is one constraint on `studio_materials`: no table, no row. The release before refuses a
database holding it (`VersionMissing`).

To go back, after step 5's fence and recovery set, as the schema owner from a checkout of this
release, in one transaction:

```sql
begin;
\i rust/migrations/0097_brand_logo.down.sql
delete from _sqlx_migrations where version = 97;
commit;
```

Then switch `current` to the release before and start it once; its migrator sees 96 applied. No row
is lost: a logo stored meanwhile stays and is drawn, but it cannot be changed or erased, and no
other can be set, until this release is back.

### Release note: key permissions 0096 (going back to the release before it)

`0096_api_key_scopes_at` adds one nullable column to `api_keys`: when a key's permissions were last
changed. No row is changed. The release before refuses a database holding it (`VersionMissing`).

Permissions changed meanwhile stay changed. One case to look at before going back: a key that held
every permission and had one taken away that Jeeta gained after the key was made gets it back on
the release before; revoke such a key first.

To go back, after step 5's fence and recovery set, as the schema owner from a checkout of this
release, in one transaction:

```sql
begin;
\i rust/migrations/0096_api_key_scopes_at.down.sql
delete from _sqlx_migrations where version = 96;
commit;
```

Then switch `current` to the release before and start it once; its migrator sees 95 applied.

### Release note: Instagram Unified Login 0095 (going back to the release before it)

`0095_instagram_unified_flow` lets a pending sign-in name the variant `instagram_unified`. It is one
constraint on `oauth_pending`: no table, no row. The release before refuses a database holding it
(`VersionMissing`).

**First take the accounts back.** The release before cannot read a credential Instagram Unified
Login gave: on a platform where `JEETA_META_INSTAGRAM_CONFIG_ID` was set, unset it and have the
owners reconnect while this release still runs (`docs/operations/instagram.md` section 6, "Going
back"), or their Instagram accounts stay disconnected on the release before until they are
connected again. Where it was never set there is nothing to do.

To go back, after step 5's fence and recovery set, as the schema owner from a checkout of this
release, in one transaction:

```sql
begin;
\i rust/migrations/0095_instagram_unified_flow.down.sql
delete from _sqlx_migrations where version = 95;
commit;
```

Then switch `current` to the release before and start it once; its migrator sees 94 applied. No row
is lost: an Instagram sign-in that was pending is refused, and is started again.

### Release note: ads book 0094 (going back to the release before it)

`0094_ads_book` adds one table: the tax on the ad platforms' bills, the bills, and when customer
lists were sent. It moves no row. The release before refuses a database holding it
(`VersionMissing`).

To go back, after step 5's fence and recovery set, as the schema owner from a checkout of this
release, in one transaction:

```sql
begin;
\i rust/migrations/0094_ads_book.down.sql
delete from _sqlx_migrations where version = 94;
commit;
```

Then switch `current` to the release before and start it once; its migrator sees 93 applied. The
saved bills and the tax are lost; the campaigns stay.

### Release note: business setup 0093 (going back to the release before it)

`0093_business_setup` adds two tables: a person's own two-step sign-in, and how a business was
started (its welcome form, the first call, who may reach its accounts, requests about personal
data). It moves no row. The release before refuses a database holding it (`VersionMissing`).

To go back, after step 5's fence and recovery set, as the schema owner from a checkout of this
release, in one transaction:

```sql
begin;
\i rust/migrations/0093_business_setup.down.sql
delete from _sqlx_migrations where version = 93;
commit;
```

Then switch `current` to the release before and start it once; its migrator sees 92 applied.
Everybody signs in with the password alone again; the welcome forms, the access checks and the
requests about personal data are lost. Write the open requests down first: they have a legal day.

### Release note: ideas board 0092 (going back to the release before it)

`0092_board` adds one table (what the ideas are planned from: competitors, trends, campaigns,
series, hashtag sets, searched words, examples, proofs, the writing rules and each account's
profile) and one column to the orders (the discount code a customer used). It moves no row. The
release before refuses a database holding it (`VersionMissing`).

To go back, after step 5's fence and recovery set, as the schema owner from a checkout of this
release, in one transaction:

```sql
begin;
\i rust/migrations/0092_board.down.sql
delete from _sqlx_migrations where version = 92;
commit;
```

Then switch `current` to the release before and start it once; its migrator sees 91 applied. The
records and the codes written since are lost; the ideas and the orders stay.

### Release note: agency numbers 0091 (going back to the release before it)

`0091_agency_numbers` adds one column to the orders (where the customer says they heard of the
business), two tables (the site's visits and carts counted by day and source, and who answers for
a knowledge card with the day it was last checked), and a budget kind for tools and subscriptions.
It moves no row. The release before refuses a database holding it (`VersionMissing`).

To go back, after step 5's fence and recovery set, as the schema owner from a checkout of this
release, in one transaction:

```sql
begin;
\i rust/migrations/0091_agency_numbers.down.sql
delete from _sqlx_migrations where version = 91;
commit;
```

Then switch `current` to the release before and start it once; its migrator sees 90 applied. The
answers, the site's counts and the cards' checks written since are lost; the orders and cards stay.

### Release note: reviews 0090 (going back to the release before it)

`0090_results_reviews` adds three tables of the past-results module: the reports and checks
written, the notices of the day, and since when each item of the work list waits. It moves no row.
The release before refuses a database holding it (`VersionMissing`).

To go back, after step 5's fence and recovery set, as the schema owner from a checkout of this
release, in one transaction:

```sql
begin;
\i rust/migrations/0090_results_reviews.down.sql
delete from _sqlx_migrations where version = 90;
commit;
```

Then switch `current` to the release before and start it once; its migrator sees 89 applied. The
reports written since are lost; the results they were read from stay.

### Release note: customer thanks 0089 (going back to the release before it)

`0089_customer_thanks` adds two columns: whether a workspace asks its customers for a video and a
word once their order is done, and what was asked and answered on each order. It rewrites no row.
The release before refuses a database holding 0089 (`VersionMissing`).

To go back, after step 5's fence and recovery set, as the schema owner from a checkout of this
release, in one transaction (before 0088's, when going back further):

```sql
begin;
\i rust/migrations/0089_customer_thanks.down.sql
delete from _sqlx_migrations where version = 89;
commit;
```

Then switch `current` to the release before and start it once; its migrator sees 88 applied. What
customers answered is lost; the files they sent and the permission kept with each stay.

### Release note: Comments 0088 (going back to the release before it)

`0088_community` adds the label and the topic of a comment (`public_items.label`, `topic`) and one
table, `community_records`: complaints, crises, jobs for a phone, comments and reviews read outside
Jeeta, and looks taken. It moves no row. The release before refuses a database holding 0088
(`VersionMissing`).

To go back, after step 5's fence and recovery set, as the schema owner from a checkout of this
release, in one transaction (before 0087's, when going back further):

```sql
begin;
\i rust/migrations/0088_community.down.sql
delete from _sqlx_migrations where version = 88;
commit;
```

Then switch `current` to the release before and start it once; its migrator sees 87 applied.

What is lost: the labels and every record of the table. The comments, their answers and the
workspace's settings stay (the release before ignores the settings it does not know).

### Release note: Verimor events 0087 (going back to the release before it)

`0087_verimor_events` widens the same check by `verimor`: what a Verimor cloud PBX tells of its
calls is stored as an inbound event. It moves no row. The release before refuses a database holding
0087 (`VersionMissing`).

To go back, after step 5's fence and recovery set, as the schema owner from a checkout of this
release, in one transaction (before 0086's, when going back further):

```sql
begin;
\i rust/migrations/0087_verimor_events.down.sql
delete from _sqlx_migrations where version = 87;
commit;
```

Then switch `current` to the release before and start it once; its migrator sees 86 applied.

Inbound events are never deleted, so the down refuses to run once a Verimor call was stored, before
anything changes. Then keep 0087 and go forward.

### Release note: Telegram events 0086 (going back to the release before it)

`0086_telegram_events` widens one check, `inbound_events_provider_check`, by `telegram`: until it,
every message a customer wrote to a connected bot was refused by the database (the webhook
answered 503) and never reached the inbox. It moves no row. The release before refuses a database
holding 0086 (`VersionMissing`).

To go back, after step 5's fence and recovery set, as the schema owner from a checkout of this
release, in one transaction (before 0085's, when going back further):

```sql
begin;
\i rust/migrations/0086_telegram_events.down.sql
delete from _sqlx_migrations where version = 86;
commit;
```

Then switch `current` to the release before and start it once; its migrator sees 85 applied.

Inbound events are never deleted, so the down refuses to run once a Telegram message was stored,
before anything changes. Then keep 0086 and go forward: the release before reads the wider check
as it reads the old one, but its migrator does not start over it.

### Release note: call recordings 0085 (going back to the release before it)

`0085_call_recordings` adds one table: `call_recordings` (which stored file is a call's
recording, and until when it is kept). It moves no row. The release before refuses a database
holding 0085 (`VersionMissing`).

To go back, after step 5's fence and recovery set, as the schema owner from a checkout of this
release, in one transaction (before 0084's, when going back further):

```sql
begin;
\i rust/migrations/0085_call_recordings.down.sql
delete from _sqlx_migrations where version = 85;
commit;
```

Then switch `current` to the release before and start it once; its migrator sees 84 applied.

What is lost: the record of which file is which call's recording. The files themselves are then
no row's, and the file clean-up of either release deletes them a day later: recordings cannot be
listened to after going back. The call policy's `recording_days` stays, unread.

### Release note: call inbound 0084 (going back to the release before it)

`0084_call_inbound` adds one table: `call_inbound` (the calls that came in, as the workspace's
inbound rules sent them; the caller's number masked). It moves no row. The release before refuses
a database holding 0084 (`VersionMissing`).

To go back, after step 5's fence and recovery set, as the schema owner from a checkout of this
release, in one transaction (before 0083's, when going back further):

```sql
begin;
\i rust/migrations/0084_call_inbound.down.sql
delete from _sqlx_migrations where version = 84;
commit;
```

Then switch `current` to the release before and start it once; its migrator sees 83 applied.

What is lost: the record of the calls that came in. The inbound rules stay in the call policy,
where the release before keeps them unread; the missed-call queue items already made stay on
their queue.

### Release note: call queues 0083 (going back to the release before it)

`0083_call_queues` adds two tables: `call_queue_items` (the people a call queue holds) and
`call_workers` (the people and agents who take calls, with their state and skills). It moves no
row. The release before refuses a database holding 0083 (`VersionMissing`).

To go back, after step 5's fence and recovery set, as the schema owner from a checkout of this
release, in one transaction (before 0082's, when going back further):

```sql
begin;
\i rust/migrations/0083_call_queues.down.sql
delete from _sqlx_migrations where version = 83;
commit;
```

Then switch `current` to the release before and start it once; its migrator sees 82 applied.

What is lost: the queues' items and the workers' states and skills. The queues themselves stay in
the call policy, where the release before keeps them unread; the calls already made stay as they
are.

### Release note: ad sharing 0082 (going back to the release before it)

`0082_ad_sharing` adds one table, `ad_shares`: a person's decisions on being shared with ad
platforms as a member of a customer-list audience (a yes or a withdrawal, the latest stands). It
moves no row. The release before refuses a database holding 0082 (`VersionMissing`).

To go back, after step 5's fence and recovery set, as the schema owner from a checkout of this
release, in one transaction (before 0081's, when going back further):

```sql
begin;
\i rust/migrations/0082_ad_sharing.down.sql
delete from _sqlx_migrations where version = 82;
commit;
```

Then switch `current` to the release before and start it once; its migrator sees 81 applied.

What is lost: the ad-sharing decisions. An audience already made at an ad platform stays there
with the people sent to it; remove it at the platform if those decisions must no longer hold.

### Release note: Telegram 0081 (going back to the release before it)

`0081_telegram` replaces one function and writes, moves or removes no row: `inbox_event_person`
finds a person in a `telegram` capability's events. The release also stores, once a bot is
connected, a new capability kind (`telegram`), conversations of that kind and a new identity kind
(`telegram`): every Telegram customer who writes to the bot adds one. The release before does not
know the identity kind and cannot read such a row. Its migrator also refuses a database holding
0081 (`VersionMissing`).

To go back, after step 5's fence and recovery set, and only with the owner's review, run this
with `psql` as the schema owner from a checkout of this release, in one transaction (before
0080's, when going back further). The 0081 down refuses to run while a `telegram` identity is
stored, so the order matters: first every reference to those rows, then the rows, then the down,
then the version. Delete each bot's webhook first (Bağlantılar, remove the Telegram connection),
or Telegram keeps calling an address the release before answers with 404.

```sql
begin;
select set_config('app.platform', 'on', true);
lock table identities in share row exclusive mode;
create temporary table gone on commit drop as
    select id, workspace_id from identities where channel = 'telegram';
update messages m set sender_identity_id = null from gone g
    where m.workspace_id = g.workspace_id and m.sender_identity_id = g.id;
update conversations c set last_inbound_identity_id = null from gone g
    where c.workspace_id = g.workspace_id and c.last_inbound_identity_id = g.id;
update merges m set moved_snapshot = jsonb_set(m.moved_snapshot, '{identities}', coalesce(
        (select jsonb_agg(e) from jsonb_array_elements(m.moved_snapshot->'identities') e
         where not exists (select 1 from gone g
                           where g.workspace_id = m.workspace_id and g.id::text = e->>'id')),
        '[]'::jsonb))
    where jsonb_typeof(m.moved_snapshot->'identities') = 'array'
      and exists (select 1 from jsonb_array_elements(m.moved_snapshot->'identities') e
                  join gone g on g.workspace_id = m.workspace_id and g.id::text = e->>'id');
delete from identities i using gone g where i.workspace_id = g.workspace_id and i.id = g.id;
\i rust/migrations/0081_telegram.down.sql
delete from _sqlx_migrations where version = 81;
commit;
```

A refusal or any error rolls all of it back. Then switch `current` to the release before and start
it once; its migrator sees 80 applied.

### Release note: past results 0080 (going back to the release before it)

`0080_results` adds one table, `results_settings`: what a workspace measures its sources by (its
goal, the sample a source needs before it may be called better, and the days compared). It moves
no row. The release before refuses a database holding 0080 (`VersionMissing`).

To go back, after step 5's fence and recovery set, as the schema owner from a checkout of this
release, in one transaction (before 0079's, when going back further):

```sql
begin;
\i rust/migrations/0080_results.down.sql
delete from _sqlx_migrations where version = 80;
commit;
```

Then switch `current` to the release before and start it once; its migrator sees 79 applied.

What is lost: the workspace's goal (the defaults hold again). The result, sale and learning
records the module read and wrote stay where they are.

### Release note: ideas 0079 (going back to the release before it)

`0079_ideas` adds one table, `ideas`: the ideas module's own records (what a piece of content will
say, its status, and the production opened from it). It moves no row. The release before refuses
a database holding 0079 (`VersionMissing`).

To go back, after step 5's fence and recovery set, as the schema owner from a checkout of this
release, in one transaction (before 0078's, when going back further):

```sql
begin;
\i rust/migrations/0079_ideas.down.sql
delete from _sqlx_migrations where version = 79;
commit;
```

Then switch `current` to the release before and start it once; its migrator sees 78 applied.

What is lost: the ideas and their statuses. The productions opened from them stay as they were,
and the ideas' `idea` records on the module map stay too.

### Release note: sales and orders 0078 (going back to the release before it)

`0078_sales` adds three tables: `sales_settings` (a workspace's stages after the sale),
`sales_orders` (the orders opened on won journeys and the stage each stands at) and `approvals`
(what was shown for approval and its answer, for every module). It moves no row. The release
before refuses a database holding 0078 (`VersionMissing`).

To go back, after step 5's fence and recovery set, as the schema owner from a checkout of this
release, in one transaction (before 0077's, when going back further):

```sql
begin;
\i rust/migrations/0078_sales.down.sql
delete from _sqlx_migrations where version = 78;
commit;
```

Then switch `current` to the release before and start it once; its migrator sees 77 applied.

What is lost: the orders, their stages and payments, and the approvals. The sales themselves stay
on their journeys (won, with product and amount), so the inbox and its sale records are as they
were.

### Release note: journey touches 0077 (going back to the release before it)

`0077_journey_touches` adds one table, `journey_touches`: where a customer came from on each
journey (the ad, post or link a message or a lead form arrived from). It moves no row. The release
before refuses a database holding 0077 (`VersionMissing`).

To go back, after step 5's fence and recovery set, as the schema owner from a checkout of this
release, in one transaction (before 0076's, when going back further):

```sql
begin;
\i rust/migrations/0077_journey_touches.down.sql
delete from _sqlx_migrations where version = 77;
commit;
```

Then switch `current` to the release before and start it once; its migrator sees 76 applied.

What is lost: the kept sources. Journeys, messages and leads are untouched; a sale recorded
since keeps its `first_touch` in its flow record.

### Release note: registered MCP clients 0076 (going back to the release before it)

`0076_mcp_oauth_clients` adds one platform-wide table, `mcp_oauth_clients`: the public clients
that registered themselves at `POST /oauth/register` (RFC 7591) to connect to the MCP endpoint
over OAuth. It moves no row. The release before refuses a database holding 0076
(`VersionMissing`).

To go back, after step 5's fence and recovery set, as the schema owner from a checkout of this
release, in one transaction (before 0075's, when going back further):

```sql
begin;
\i rust/migrations/0076_mcp_oauth_clients.down.sql
delete from _sqlx_migrations where version = 76;
commit;
```

Then switch `current` to the release before and start it once; its migrator sees 75 applied.

What is lost: the registrations. A client that registered itself cannot start a new
authorization against the release before (it has no registration endpoint); connections already
approved through one keep working until revoked, since a grant carries its client's id itself.

### Release note: agents' upload links 0075 (going back to the release before it)

`0075_studio_upload_links` adds one table, `studio_upload_links`: the short-lived, single-use
links an agent asks for with `jeeta_studio_file_upload_link` and sends a file from its own
machine to (`PUT /mcp/upload/<token>`). It moves no row. The release before refuses a database
holding 0075 (`VersionMissing`).

To go back, after step 5's fence and recovery set, as the schema owner from a checkout of this
release, in one transaction (before 0074's, when going back further):

```sql
begin;
\i rust/migrations/0075_studio_upload_links.down.sql
delete from _sqlx_migrations where version = 75;
commit;
```

Then switch `current` to the release before and start it once; its migrator sees 74 applied.

What is lost: the links not yet used (each lives 15 minutes). Files already sent through a link
stay, as any `jeeta_studio_file_upload`.

### Release note: private device commands 0074 (going back to the release before it)

`0074_device_command_private` adds one column, `device_commands.private` (default `false`): a
`text` command typed through the panel's phone screen as private (a password) is shown nowhere
and its value is wiped when the command ends. It moves no row. The release before refuses a
database holding 0074 (`VersionMissing`).

To go back, after step 5's fence and recovery set, as the schema owner from a checkout of this
release, in one transaction (before 0073's, when going back further):

```sql
begin;
\i rust/migrations/0074_device_command_private.down.sql
delete from _sqlx_migrations where version = 74;
commit;
```

Then switch `current` to the release before and start it once; its migrator sees 73 applied.

What is lost: which commands were private. Their values are already wiped once they ended; one
still queued (at most five minutes old) would be shown with its value by the release before.

### Release note: device pairing 0073 (going back to the release before it)

`0073_device_pairings` adds one platform table, `device_pairings`: a device bridge that has no key
makes its own, sends only the key's hash, and shows a short code that a person approves in a
workspace. It moves no row. The release before refuses a database holding 0073 (`VersionMissing`).

To go back, after step 5's fence and recovery set, as the schema owner from a checkout of this
release, in one transaction (before 0072's, when going back further):

```sql
begin;
\i rust/migrations/0073_device_pairings.down.sql
delete from _sqlx_migrations where version = 73;
commit;
```

Then switch `current` to the release before and start it once; its migrator sees 72 applied.

What is lost: pairing codes still waiting for approval (they expire within 30 minutes anyway).
Bridges already paired keep their keys. A bridge still waiting for its code must be given a key
issued in the panel instead.

### Release note: mail sign-in 0072 (going back to the release before it)

`0072_mail_oauth` widens three checks of `oauth_pending` so a mailbox can be connected by signing
in with Google or Microsoft (provider `mail`, apps and flows `google_mail`, `microsoft_mail`). It
adds no table and moves no row. The release before refuses a database holding 0072
(`VersionMissing`).

To go back, after step 5's fence and recovery set, as the schema owner from a checkout of this
release, in one transaction (before 0071's, when going back further):

```sql
begin;
\i rust/migrations/0072_mail_oauth.down.sql
delete from _sqlx_migrations where version = 72;
commit;
```

Then switch `current` to the release before and start it once; its migrator sees 71 applied.

What is lost: mail sign-ins still pending (they expire within 30 minutes anyway). Mailboxes already
connected by signing in stay, but the release before cannot use them: connect them again with an
app password.

### Release note: e12 owner address 0071 (going back to the release before it)

`0071_fix_e12_owner_email` is a data fix, not a schema change: it corrects one user's sign-in
address (`jeenakhuram@gmail.com` to `jeenakhurram@gmail.com`) when the first exists and the second
is free. It adds, drops and moves nothing else. The release before reads the same tables, but its
migrator refuses a database holding 0071 (`VersionMissing`).

To go back, after step 5's fence and recovery set, as the schema owner from a checkout of this
release, in one transaction (before 0070's, when going back further):

```sql
begin;
\i rust/migrations/0071_fix_e12_owner_email.down.sql
delete from _sqlx_migrations where version = 71;
commit;
```

Then switch `current` to the release before and start it once; its migrator sees 70 applied.

What is lost: nothing. The corrected address stays, which is what the owner needs.

### Release note: email verification 0070 (going back to the release before it)

`0070_email_verifications` adds one table, `email_verifications`: at most one row per user who
registered while account mail was configured (the hash of their latest link, when it was mailed,
when it expires, when they opened it). It changes no other table and moves or removes no row; an
account with no row (every account registered before this release) signs in as before. The release
before reads no such table and has no `/api/auth/verify-email` or `/api/auth/resend-verification`,
and its migrator refuses a database holding 0070 (`VersionMissing`).

To go back, after step 5's fence and recovery set, as the schema owner from a checkout of this
release, in one transaction (before 0069's, when going back further):

```sql
begin;
\i rust/migrations/0070_email_verifications.down.sql
delete from _sqlx_migrations where version = 70;
commit;
```

Then switch `current` to the release before and start it once; its migrator sees 69 applied.

What is lost is only whether an email was verified: an account still waiting for its link can sign
in again without it, and a link mailed before the switch leads nowhere.

### Release note: module graph 0069 (going back to the release before it)

`0069_flow_records` adds two tables, `flow_records` and `flow_receipts`: the records modules put
down for the modules that consume their kind, and each consumer's mark on one. It gives
`flow.work` to the owner and manager system roles. It changes no other table and moves or removes
no row. The release before reads no such table, has no `/api/flow` routes and no `jeeta_flow_*`
tools, skips the `flow.work` key it does not know, and its migrator refuses a database holding
0069 (`VersionMissing`).

To go back, after step 5's fence and recovery set, as the schema owner from a checkout of this
release, in one transaction (before 0068's, when going back further):

```sql
begin;
\i rust/migrations/0069_flow_records.down.sql
delete from _sqlx_migrations where version = 69;
commit;
```

Then switch `current` to the release before and start it once; its migrator sees 68 applied.

What is lost: every record and every mark (the down drops both tables) and `flow.work` on the
system roles; a custom role or an API key keeps the key, which the release before ignores. A
builtin module's declarations are never stored (the catalog gives them), so a registry reads as
before; but a workspace's own module that declares `consumes` or `produces` keeps them in
`workspace_modules.data`, and the release before refuses a stored blueprint with fields it does
not know. Before going back, find such workspaces (`select workspace_id from workspace_modules
where data::text like '%"consumes"%' or data::text like '%"produces"%'`) and remove the two keys
from those blueprints in the same transaction, or restore their rows from the recovery set.

### Release note: password reset 0068 (going back to the release before it)

`0068_password_resets` adds one table, `password_resets`: one row per password reset link the
server mailed (the hash of the link's token, its user, when it expires, when it was spent). It
changes no other table and moves or removes no row. The release before reads no such table and
has no `/api/auth/forgot-password` or `/api/auth/reset-password`, and its migrator refuses a
database holding 0068 (`VersionMissing`).

To go back, after step 5's fence and recovery set, as the schema owner from a checkout of this
release, in one transaction (before 0067's, when going back further):

```sql
begin;
\i rust/migrations/0068_password_resets.down.sql
delete from _sqlx_migrations where version = 68;
commit;
```

Then switch `current` to the release before and start it once; its migrator sees 67 applied.

What is lost is only the open reset links: a link mailed before the switch stops working, and the
person asks the operator instead. Passwords already reset stay as they were set. The release
before ignores the `JEETA_ACCOUNT_MAIL_*` variables; they may stay in the environment file.

### Release note: design module 0067 (going back to the release before it)

`0067_designs` adds the design module's four tables (`designs`, `design_versions`, `design_files`,
`design_work_orders`) and gives `design.work` to the owner and manager system roles. It changes
no other table and moves or removes no row. Once a workspace installs the module and an agent
saves a part, the release also stores rows in those four tables, each file's bytes in the file
store under its row's id, the `design` entry of the workspace's module registry, and `design.work`
wherever a workspace granted it (a custom role, or an API key's scopes, an MCP connection's key
among them). The release before reads none of the four tables, and its migrator refuses a
database holding 0067 (`VersionMissing`).

To go back, after step 5's fence and recovery set, and only with the owner's review, as the
schema owner from a checkout of this release, in one transaction (before 0066's, when going back
further):

```sql
begin;
\i rust/migrations/0067_designs.down.sql
delete from _sqlx_migrations where version = 67;
commit;
```

Then switch `current` to the release before and start it once; its migrator sees 66 applied.

What is lost is every part: its versions, their checks, its files' rows and its work orders go
with the tables, and nothing in the release before shows them. Step 5's recovery set holds them;
when the workshop still works from a work order, export `design_work_orders` and the files it
needs first, and decide with the owner. What stays:

- The files' bytes stay in the file store. No row names them in the release before, so its sweep
  of unreferenced files deletes them.
- `design.work` leaves the system roles only. A custom role or an API key that a workspace gave
  it keeps the key; the release before skips a stored key it does not know (with
  a warning in the journal), so such a key opens nothing there, and opens the module again when
  this release is deployed again.
- A workspace's module registry keeps its `design` entry until that workspace's registry is
  written again: the release before drops a builtin module it does not have when it reads one. A
  workspace installs the module again after this release is deployed again.

### Release note: TikTok direct messages 0066 (going back to the release before it)

`0066_tiktok_direct_messages` changes one constraint and replaces two functions, and writes, moves
or removes no row: `oauth_pending.app` accepts `tiktok_dm` (a TikTok Business Messaging sign-in
under way), `inbox_mask_personal` also masks a TikTok direct message's conversation id
(`tiktok_conversation`), and `inbox_event_person` finds a person in a `tiktok_dm` capability's
events. The release also stores, once an account is connected, a new capability kind
(`tiktok_dm`), conversations of that kind and a new identity kind (`tiktok_dm`): every TikTok
customer who writes adds one. The release before does not know the identity kind and cannot read
such a row: it fails on those people when it shows them, answers them, merges them and erases
them. Its migrator also refuses a database holding 0066 (`VersionMissing`).

To go back, after step 5's fence and recovery set, and only with the owner's review, run this
with `psql` as the schema owner from a checkout of this release (the `\i` path is the
repository's), in one transaction (before 0065's, when going back further). The 0066 down refuses
to run while a `tiktok_dm` identity is stored, so the order matters: first every reference to
those rows, then the rows, then the down, then the version.

```sql
begin;
select set_config('app.platform', 'on', true);
lock table identities in share row exclusive mode;
create temporary table gone on commit drop as
    select id, workspace_id from identities where channel = 'tiktok_dm';
-- The two foreign keys to identities: a message's sender and a conversation's latest sender.
update messages m set sender_identity_id = null from gone g
    where m.workspace_id = g.workspace_id and m.sender_identity_id = g.id;
update conversations c set last_inbound_identity_id = null from gone g
    where c.workspace_id = g.workspace_id and c.last_inbound_identity_id = g.id;
-- A merge's record of the identities it moved, which its undo puts back by id.
update merges m set moved_snapshot = jsonb_set(m.moved_snapshot, '{identities}', coalesce(
        (select jsonb_agg(e) from jsonb_array_elements(m.moved_snapshot->'identities') e
         where not exists (select 1 from gone g
                           where g.workspace_id = m.workspace_id and g.id::text = e->>'id')),
        '[]'::jsonb))
    where jsonb_typeof(m.moved_snapshot->'identities') = 'array'
      and exists (select 1 from jsonb_array_elements(m.moved_snapshot->'identities') e
                  join gone g on g.workspace_id = m.workspace_id and g.id::text = e->>'id');
delete from identities i using gone g where i.workspace_id = g.workspace_id and i.id = g.id;
\i rust/migrations/0066_tiktok_direct_messages.down.sql
delete from _sqlx_migrations where version = 66;
commit;
```

A refusal or any error rolls all of it back. A TikTok sign-in started in the last half hour keeps
the widened constraint (the down leaves it while such a flow is pending); run the transaction again
once the purge job deleted it. Then switch `current` to the release before and start it once; its
migrator sees 65 applied.

What is lost is the link between a person and their TikTok id:

- A person known only by their TikTok id is left with no identity. The release before shows them
  under their name, and their conversation without a channel it knows; it neither reads nor answers
  TikTok messages (it serves no `tiktok_dm` capability: probes and refreshes of one find no
  adapter, and the inbox consumer leaves TikTok events alone).
- Erase anyone who asked to be erased before going back: the release before's erasure does not
  find their TikTok events.
- Erasure tombstones of the kind stay (`erased_identities`); the release before never reads them.

### Release note: inbox latest first 0065 (going back to the release before it)

`0065_inbox_latest_first` adds three indexes: two on `conversations` for the inbox's newest-first
order (by the latest inbound message, else the latest outbound one, else the creation; across the
workspace and per capability kind) and one on `messages` for each list row's preview of its latest
message. It changes the schema only: no table or column, and no row is written, moved or removed.
The release before does not use the indexes, and its migrator refuses a database holding 0065
(`VersionMissing`).

To go back, after step 5's fence and recovery set, and only with the owner's review, as the
schema owner from a checkout of this release, in one transaction (before 0064's, when going back
further):

```sql
begin;
\i rust/migrations/0065_inbox_latest_first.down.sql
delete from _sqlx_migrations where version = 65;
commit;
```

Then switch `current` to the release before and start it once; its migrator sees 64 applied.

What is lost: nothing but the indexes. The release before lists the inbox by queue, oldest
conversation first, without previews.

### Release note: MCP OAuth 0064 (going back to the release before it)

`0064_mcp_oauth` adds four tables: the MCP endpoint's pending OAuth authorization requests
(`mcp_oauth_requests`, platform-wide) and, per workspace with forced row-level security, the
grants people approved (`mcp_oauth_grants`), their authorization codes (`mcp_oauth_codes`) and
their tokens (`mcp_oauth_tokens`). It changes the schema only: no existing row is written, moved
or removed (125 tables). A grant is backed by an ordinary `api_keys` row no bearer can present.
The release before has no OAuth, does not read the tables, and its migrator refuses a database
holding 0064 (`VersionMissing`).

To go back, after step 5's fence and recovery set, and only with the owner's review, as the
schema owner from a checkout of this release, in one transaction (before 0063's, when going back
further):

```sql
begin;
\i rust/migrations/0064_mcp_oauth.down.sql
delete from _sqlx_migrations where version = 64;
commit;
```

Then switch `current` to the release before and start it once; its migrator sees 63 applied.

What is lost: every Claude connector approved since stops working (the release before answers
its tokens `401`, and its discovery paths serve the panel's page again); the API key rows behind
the grants are revoked by the down, so the Agents page lists them as revoked keys. Pending
requests, codes and tokens go with their tables. API keys are untouched.

### Release note: email files 0063 (going back to the release before it)

`0063_email_files_by_their_bytes` adds `mail_files.mime`: an inbound email file whose bytes are an
image, an audio or a video (checked as a chat file is) is kept in the file store with that type and
shown or played in the thread; every other email file stays a download. It changes the schema
only: no row is written, moved or removed. The release before does
not read the column, and its migrator refuses a database holding 0063 (`VersionMissing`).

To go back, after step 5's fence and recovery set, and only with the owner's review, as the
schema owner from a checkout of this release, in one transaction (before 0062's, when going back
further):

```sql
begin;
\i rust/migrations/0063_email_files_by_their_bytes.down.sql
delete from _sqlx_migrations where version = 63;
commit;
```

Then switch `current` to the release before and start it once; its migrator sees 62 applied.

What is lost: the type of the email files kept since; the release before lists them as files and
hands them out as downloads (its download address serves any stored file as
`application/octet-stream`), so a photo is downloaded rather than shown. An email too large to be
read whole, filed since as `[email too large]` with its text, keeps that body, which the release
before shows as text; the release before rejects such an email again (`mail_rejected`). A shared reel or post keeps
its page address on the line after its marker, which the release before shows as text; the
given-up file rows of shared reels and posts that a page read removed are not put back (they were
never files), and the release before records a lost file for each new one again.

### Release note: chat content 0062 (going back to the release before it)

`0062_chat_content_every_kind` lets a file whose message its sender deleted end `deleted` with the
reason `unsent`, lets the guard of `inbound_events` mask exactly such a message's event (as an
erasure masks one, marked `unsent`), and masks a WhatsApp form's answers and an order's items with
a person's erasure. The release before cannot read a row of reason `unsent` (it fails on a page
that shows one), and its migrator refuses a database holding 0062 (`VersionMissing`).

To go back, after step 5's fence and recovery set, and only with the owner's review, as the
schema owner from a checkout of this release, in one transaction (before 0061's, when going back
further):

```sql
begin;
\i rust/migrations/0062_chat_content_every_kind.down.sql
delete from _sqlx_migrations where version = 62;
commit;
```

Then switch `current` to the release before and start it once; its migrator sees 61 applied.

What is lost: the rows of the files whose messages were deleted (their bytes were already gone).
Their messages keep the body `[deleted]`, and messages of the new kinds keep their markers
(`[location: …]`, `[contact: …]`, `[reaction: …]`, `[order]`, `[form reply]`), which the release
before shows as text. The events masked `unsent` stay masked. A story is no longer opened from the
thread (the release before has no such route). A WhatsApp reaction taken back is stored by the
release before as an empty message again.

### Release note: failing inbound events (going back to the release before it)

This release adds no migration. It records an inbound event whose consumption fails as `failed`
in `event_consumption` (with a retry time), and gives up on one as `abandoned`. The release before
knows neither outcome: it would never try a `failed` event again. Before switching `current` back,
after step 5's fence and recovery set, make every failing event due again in the form the release
before retries, with `psql`, in one transaction:

```sql
begin; select set_config('app.platform', 'on', true);
update event_consumption set outcome = 'retry_due', retry_at = null where consumer = 'inbox@2' and outcome = 'failed';
commit;
```

`abandoned` rows and the new fields of `inbox.event.abandoned` entries (`reason`, `state`) are
harmless to the release before: it never lists an `abandoned` event, and it shows those entries
by their kind alone.

### Release note: Studio timestamps become RFC 3339 text

From the release carrying `jt_studio::time_compat`, every Studio timestamp is written, and
returned by MCP and the panel, as RFC 3339 text instead of `time`'s 9-element tuple. Stored rows
and older ledger payloads keep their tuples and keep decoding (the reader accepts both); nothing
is rewritten by a migration. One visible effect for at most 24 hours after the deploy: a Studio
request key created before it and replayed after it digests a differently encoded payload and is
answered `409 CONFLICT` "request key payload mismatch" (`studio_request_keys` keep 24 hours).
Agents treat that as "do not retry blindly"; a fresh request key succeeds. Do not roll back to a
release without `time_compat` once new rows are written: it cannot read the text timestamps.

## Backup and restore prerequisites

The full procedure is in [backup-restore.md](backup-restore.md). Before
live recovery acceptance, provision protected, separately mounted backup storage,
a nightly full backup, continuous WAL archiving, physical base backups and a
monthly owner-run restore drill. Target **RPO 24 h / RTO 1 h**; retain 30 daily
logical sets and a verified 30-day base/WAL chain. Prune only after a newer
complete chain is verified, never the only recoverable key/base/WAL set.

Logical recipe (inside the implemented backup procedure, with private paths and
protected libpq service/passfile; `backup_dir` denotes its recovery-set directory):

```sh
pg_dump --format=custom --file="$backup_dir/database.dump" --dbname=service=jeeta_backup
pg_restore --exit-on-error --no-owner --dbname=service=jeeta_restore "$backup_dir/database.dump"
```

The restore service must name an explicit disposable isolated target, never
production. Quiesce writes by stopping the application and blocking ingress
before the dump and FileStore snapshot; resume only after both snapshots and
checksums are complete. Recover matching DB, uploads/publication evidence,
manifest/schema/config metadata and the separately protected **same master key**.
Panel assets are replaceable release content; FileStore data is not. Verify DB
references against file checksums, not just a successful dump exit code.

PITR is a separate path: PostgreSQL `archive_mode=on`, a verified archive command
and destination, and `pg_basebackup` physical base backups with a continuous
matching WAL chain. **WAL cannot be replayed onto a pg_dump restore.** Preserve
FileStore data append-only through the PITR retention window and snapshot at
base backups and before drills. Verify archive successes and destination data;
a nightly timer firing is not evidence of either backup or WAL health.

The owner runs and records monthly, using protected paths:

```text
/opt/jeeta/current/scripts/restore-drill.sh <recovery-set> <isolated-target-config>
```

The drill must reject source/target collisions, production origins and nonempty
targets; check manifest/schema against the matching binary **before serve can
auto-migrate**. Disable jobs and block all provider egress and production
webhooks at the network boundary. Prove tenant RLS, sealed-canary equality without
printing plaintext, file integrity, ledger/payment/entitlement state and unknown
outbox preservation. Wrong/missing keys and missing files must fail; PITR must
prove records before/after the target boundary. Record measured data loss and
recovery elapsed time against RPO/RTO. Provider tokens may require reconnection;
restoring the database does not roll back an external provider. Do not enable
jobs automatically after the drill. **Until this drill passes, deployment is
not recovery-ready.**
