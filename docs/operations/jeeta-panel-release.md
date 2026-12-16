# Jeeta panel release: staging → yeni

The current Rust panel lives in `rust/panel/`. The older `frontend/` and
`.github/workflows/deploy.yml` belong to the Node stack at `jeetagrowth.com`.
Pushing a `v*.*.*` tag or dispatching **Release Deploy** updates that older stack;
neither action promotes the Rust panel to staging or yeni.

## Build and verification

The **Rust** workflow runs for changes under `rust/**` or its own workflow file:
pushes to `main` and `design/**`, pull requests, and manual runs. It checks the
backend and panel. On every push and manual run, and on a pull request that changes what the
package is built from, it builds a complete production candidate and uploads
`jeeta-release-<full SHA>` containing `jeeta-release.tar`. It does not publish or
deploy. Artifacts expire after 14 days; preserve the selected candidate and its
checksums before expiry.

Use one reviewed commit and its successful Rust run. Record the full commit SHA,
run URL, artifact ID/digest, archive checksum and package `manifest.json`.
Confirm `source_revision`, binary/panel checksums and migration inventory match
the selected candidate. Promote that same complete archive after staging passes;
the panel and binary are released together. Follow [deployment.md](deployment.md)
for the package format, production build boundaries and schema compatibility.

## Existing delivery path

The repository records these service assignments in
[tiktok.md](tiktok.md#2-environment):

| Environment | Host | Service | Environment file |
| --- | --- | --- | --- |
| Staging | `staging.jeetagrowth.com` | `jeeta-staging.service` | `/etc/jeeta-staging/jeeta.env` |
| Production Rust | `jeetagrowth.com` | `jeeta.service` | `/etc/jeeta/jeeta.env` |

The [voice release plan](../superpowers/plans/2026-10-29-voice-sidecar-free-path-plan.md#task-e1-owner-ok-release-the-core-changes-staging-then-prod)
documents the existing server-local sequence below. These scripts are outside
this repository; inspect their current behavior and the installed revision before
using them. The commands run on the deployment server after the verified archive
has been transferred there. Replace `<sha8>` with the candidate's short SHA.

1. Prepare a verified staging recovery set as required by
   [deployment.md](deployment.md#upgrade-and-rollback). The existing plan records
   the database backup and upgrade commands:

   ```sh
   STAMP=$(date +%Y%m%d%H%M)
   sudo -u postgres pg_dump -p 5437 -Fc jeeta > /var/backups/jeeta-staging/pre-<sha8>-$STAMP.dump
   ls -l /var/backups/jeeta-staging/pre-<sha8>-$STAMP.dump
   /root/staging-upgrade.sh /root/jeeta-release-<sha8>.tar
   curl -fsS http://127.0.0.1:8091/readyz
   journalctl -u jeeta-staging --since "-5 min" -p warning --no-pager | head
   ```

2. Verify staging in the browser: sign-in, navigation, changed pages, forms,
   responsive layouts, keyboard access and existing dark/light themes. Record
   the candidate SHA and results. A readiness response alone does not verify the
   panel or its interactions. Review the candidate's migrations even when the
   intended change is visual.
3. After staging validation and the release authorization, use the same archive
   for yeni. The existing plan records that the production script takes a backup,
   checks compatibility, swaps the release and checks readiness:

   ```sh
   /root/upgrade.sh /root/jeeta-release-<sha8>.tar
   curl -fsS http://127.0.0.1:8090/readyz
   ```

   Confirm the installed SHA, public panel/API behavior and relevant service logs.

## Automatic production deploy (CI)

Since 2026-12-10 the **Rust** workflow's `deploy-production` job ships every push
to `design/jeeta-refinement` to `jeetagrowth.com` once all checks pass:

1. It skips when the commit is no longer the branch tip (the newer push's run
   deploys instead), and refuses a revision that does not descend from the one
   installed, so production never moves backwards by accident.
2. It downloads that run's own `jeeta-release-<sha>` artifact, checks the
   manifest's `source_revision` and clean build, and streams the tar over SSH.
3. On the host the key can only run `rust/deploy/ci-deploy.sh` (installed as
   `/usr/local/sbin/jeeta-ci-deploy`, forced command). It verifies checksum,
   revision and schema, takes a host lock, runs
   `/root/publish-prod.sh <sha> <sha256> <schema>` (rehearsal, verified backup,
   swap, readiness), then confirms `/opt/jeeta/current/REVISION` and `readyz`.
   Any failure fails the job; the previous release keeps running unless
   publish-prod.sh itself swapped it.
4. Quick swap: when the candidate's migrations (versions and checksums) are
   exactly the installed release's, the wrapper skips publish-prod.sh's fenced
   backup bracket (about a minute offline) and instead unpacks the release next
   to the installed one, switches `current`, restarts `jeeta.service` and waits
   for `readyz`; if that fails it switches back and restarts the old release.
   This is the symlink-only case [deployment.md](deployment.md#upgrade-and-rollback)
   allows; the nightly verified backup and WAL archive still cover the data.
   Every release that adds or changes a migration takes the full path. Create
   `/etc/jeeta/ci-deploy-no-fast-swap` on the host to force the full path always.

Credentials: by default the job uses the repository's existing
`SSH_PRIVATE_KEY_BASE64` / `SSH_KNOWN_HOSTS` secrets (the same host the old
`deploy.yml` used), installs `ci-deploy.sh` on the host each run and calls it.
To narrow that to a key that can only deploy, run once, from a computer where
`ssh jeeta` works as root:
`bash rust/deploy/setup-ci-deploy.sh`. It creates a dedicated key, binds it to
the forced command, and stores `JEETA_DEPLOY_SSH_KEY`, `JEETA_DEPLOY_KNOWN_HOSTS`
and `JEETA_DEPLOY_HOST` as repository secrets.

Provider app keys: the Google and Microsoft sign-in apps' keys
(`JEETA_GOOGLE_CLIENT_ID/SECRET`, `JEETA_MICROSOFT_CLIENT_ID/SECRET`) are
repository secrets, not files on a laptop. After each deploy the job's "Provider
app keys" step hands the set ones to `ci-deploy.sh provider-apps`, which writes
only those four names into `/etc/jeeta/jeeta.env`, restarts `jeeta.service` only
when one changed, and puts the previous file back if the service does not come
back ready. A changed secret takes effect on the next deploy. Google client:
project `jeetagrowth`, Web client "Jeeta web" (redirects
`/oauth/callback/google_mail` and `/oauth/callback/google`); Gmail's
`https://mail.google.com/` scope is restricted and unverified, so Google shows an
"unverified app" screen and caps it at 100 users until Google verifies the app.

Redeploy: re-run the job. Roll back: revert on the branch (CI deploys the
revert), or run publish-prod.sh / upgrade.sh with an earlier release by hand,
observing the schema rules below. Host log: `journalctl -t jeeta-ci-deploy`.

## Limits and recovery

There is no staging-to-yeni promotion job in GitHub Actions; CI deploys straight
to production after the checks.
The host assignments and commands above are repository documentation, not proof
of a host's current installed revision or script contents. Deployment access,
archive transfer, runtime configuration and execution remain server operations.
Do not print service environment files or place credentials in release artifacts.

Retain the previous complete release and matching recovery set. Follow
[deployment.md](deployment.md#upgrade-and-rollback) if an upgrade fails: an old
binary must not run against a newer schema. A symlink-only rollback is allowed
only while the database still matches the prior release's schema; otherwise use
the documented recovery process and preserve newer runtime data. Switching
`jeetagrowth.com` from the old stack to Rust is a separate
[v1 cutover](v1-cutover.md).
