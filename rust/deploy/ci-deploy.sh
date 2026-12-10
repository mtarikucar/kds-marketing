#!/usr/bin/env bash
# Forced command for the GitHub Actions production deploy key.
#
# Installed on the production host as /usr/local/sbin/jeeta-ci-deploy and bound to ONE key in
# /root/.ssh/authorized_keys with
#   command="/usr/local/sbin/jeeta-ci-deploy",restrict ssh-ed25519 AAAA... jeeta-ci-deploy
# so that key can do exactly two things, whatever the client asks to run:
#
#   status                         print the installed source revision (full SHA)
#   deploy <sha> <sha256> <schema> read a release tar on stdin, verify it, run publish-prod.sh
#
# The release procedure itself (rehearsal on a database copy, verified backup, swap, readiness)
# stays in /root/publish-prod.sh; this wrapper only receives the archive, refuses anything that
# does not match what CI says it built, serialises deploys and checks the result afterwards.
# Rollback and manual redeploys keep using publish-prod.sh / upgrade.sh by hand as before.
set -euo pipefail
umask 077

PUBLISH=${JEETA_PUBLISH_SCRIPT:-/root/publish-prod.sh}
CURRENT=${JEETA_CURRENT_LINK:-/opt/jeeta/current}
READYZ=${JEETA_READYZ_URL:-http://127.0.0.1:8090/readyz}
STAGE_DIR=${JEETA_STAGE_DIR:-/root}
LOCK=${JEETA_DEPLOY_LOCK:-/run/lock/jeeta-ci-deploy.lock}
MAX_BYTES=${JEETA_MAX_RELEASE_BYTES:-2147483648}   # 2 GiB: refuse a runaway upload
LOG_TAG=jeeta-ci-deploy

log() { printf '%s %s\n' "$(date -u +%FT%TZ)" "$*"; logger -t "$LOG_TAG" -- "$*" 2>/dev/null || true; }
die() { log "ERROR: $1"; exit "${2:-1}"; }

installed_revision() {
  if [ -r "$CURRENT/REVISION" ]; then tr -d '[:space:]' < "$CURRENT/REVISION"; echo; return; fi
  if [ -r "$CURRENT/manifest.json" ]; then
    python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["source_revision"])' "$CURRENT/manifest.json"
    return
  fi
  echo unknown
}

set -f  # no globbing of the client's words
# shellcheck disable=SC2206  # word splitting of the client's command is the point here
args=(${SSH_ORIGINAL_COMMAND:-})
# Accept the command with or without the wrapper's own name in front.
[ "${args[0]:-}" = jeeta-ci-deploy ] && args=("${args[@]:1}")

case "${args[0]:-}" in
  status)
    installed_revision
    ;;

  deploy)
    [ "${#args[@]}" -eq 4 ] || die "usage: deploy <full-sha> <sha256> <schema>" 64
    sha=${args[1]} sum=${args[2]} schema=${args[3]}
    [[ $sha =~ ^[0-9a-f]{40}$ ]] || die "bad revision '$sha'" 64
    [[ $sum =~ ^[0-9a-f]{64}$ ]] || die "bad sha256 '$sum'" 64
    [[ $schema =~ ^[0-9]+$ ]] || die "bad schema '$schema'" 64

    # One deploy at a time on this host, CI or not. Wait rather than fail: GitHub already queues.
    exec 9>"$LOCK"
    flock -w 3600 9 || die "another deploy held the lock for an hour" 75

    tar_path="$STAGE_DIR/jeeta-release-${sha:0:8}.tar"
    part="$tar_path.part.$$"
    trap 'rm -f "$part"' EXIT
    log "receiving $sha (schema $schema)"
    head -c "$((MAX_BYTES + 1))" > "$part"
    size=$(stat -c %s "$part")
    [ "$size" -le "$MAX_BYTES" ] || die "archive larger than $MAX_BYTES bytes" 65
    got=$(sha256sum "$part" | cut -d' ' -f1)
    [ "$got" = "$sum" ] || die "checksum mismatch: got $got, CI said $sum" 65

    # The archive must be the build of exactly this revision and schema.
    manifest=$(tar -xOf "$part" jeeta-release/manifest.json) || die "archive has no jeeta-release/manifest.json" 65
    read -r m_rev m_schema < <(python3 -c 'import json,sys; m=json.load(sys.stdin); print(m["source_revision"], m["schema_version"])' <<<"$manifest")
    [ "$m_rev" = "$sha" ] || die "manifest revision $m_rev is not $sha" 65
    [ "$m_schema" = "$schema" ] || die "manifest schema $m_schema is not $schema" 65
    mv -f "$part" "$tar_path"
    trap - EXIT

    before=$(installed_revision)
    if [ "$before" = "$sha" ]; then
      log "$sha is already installed; nothing to do"
      curl -fsS --max-time 10 "$READYZ" >/dev/null || die "already installed but readyz fails" 70
      exit 0
    fi

    log "publishing $sha over $before with $PUBLISH"
    if ! "$PUBLISH" "$sha" "$sum" "$schema"; then
      die "publish-prod.sh failed; installed revision is now $(installed_revision)" 70
    fi

    after=$(installed_revision)
    [ "$after" = "$sha" ] || die "publish-prod.sh exited 0 but installed revision is $after" 70
    for _ in $(seq 1 30); do
      if curl -fsS --max-time 5 "$READYZ" >/dev/null; then
        log "live: $sha (was $before)"
        # Keep the five newest staged archives; older ones are only disk.
        set +f; ls -1t "$STAGE_DIR"/jeeta-release-*.tar 2>/dev/null | tail -n +6 | xargs -r rm -f --
        exit 0
      fi
      sleep 2
    done
    die "installed $sha but readyz did not answer within 60s" 70
    ;;

  *)
    die "refused: '${SSH_ORIGINAL_COMMAND:-}' (allowed: status | deploy <sha> <sha256> <schema>)" 64
    ;;
esac
