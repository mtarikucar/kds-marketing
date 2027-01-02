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
#   legal-pages                    read a tar of the static legal pages (privacy.html,
#                                  terms.html, data-deletion.html) on stdin and install the
#                                  changed ones where nginx serves /privacy, /terms, /data-deletion
#   landing-pages                  read a tar of the public home page (site/landing: index.html,
#                                  en/index.html, assets/) on stdin and install it where nginx
#                                  already serves it for visitors who are not signed in
#   provider-apps                  read NAME=value lines on stdin (provider app keys kept as
#                                  repository secrets), write the allowed ones into the service
#                                  env file, restart only if something changed
#   offsite-copy                   read the key of the store of the copies away from this server on
#                                  stdin and set the nightly backup up to send them there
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
# Quick swap for releases that add no migration (see fast_swap). Turn it off without a code change
# by creating this file on the host; every deploy then takes the full publish-prod.sh path.
FAST_OFF=${JEETA_FAST_SWAP_OFF_FILE:-/etc/jeeta/ci-deploy-no-fast-swap}
SERVICE=${JEETA_SERVICE:-jeeta.service}
ENV_FILE=${JEETA_ENV_FILE:-/etc/jeeta/jeeta.env}
RECOVERY_ENV=${JEETA_RECOVERY_ENV_FILE:-/etc/jeeta/recovery.env}
OFFSITE_URL=https://backups.jeetagrowth.com
# Where nginx serves the static legal pages from (/etc/nginx/snippets/jeeta-legal.conf).
LEGAL_DIR=${JEETA_LEGAL_DIR:-/var/www/jeeta-legal}
LEGAL_PAGES="privacy.html terms.html data-deletion.html"
LEGAL_MAX_BYTES=1048576
# Where nginx serves the public home page from. Left empty, the one directory under /var/www that
# holds index.html beside assets/landing.css is used; none or several refuses.
LANDING_DIR=${JEETA_LANDING_DIR:-}
LANDING_ROOT=${JEETA_LANDING_ROOT:-/var/www}
LANDING_MAX_BYTES=16777216
# The only names provider-apps may write: OAuth apps of the platform, never database, sealing or
# deploy settings.
# JEETA_INSTAGRAM_COMMENT_SCOPES is that app's switch for its comment permission.
# JEETA_PAYTR_* is the store that collects the price of the showcase's modules; JEETA_MODULES_KEY
# opens the Worker they run in.
# JEETA_SENTRY_DSN rides along: it is Sentry's client key (write-only, meant to sit in shipped
# apps), an https URL with the key before the @.
PROVIDER_APP_VARS="JEETA_GOOGLE_CLIENT_ID JEETA_GOOGLE_CLIENT_SECRET JEETA_MICROSOFT_CLIENT_ID JEETA_MICROSOFT_CLIENT_SECRET JEETA_INSTAGRAM_COMMENT_SCOPES JEETA_SENTRY_DSN JEETA_PAYTR_MERCHANT_ID JEETA_PAYTR_MERCHANT_KEY JEETA_PAYTR_MERCHANT_SALT JEETA_PAYTR_TEST JEETA_MODULES_KEY"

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


# The candidate's migrations (versions and checksums) are exactly the installed release's: nothing
# for the database to do, so the release can be swapped with a plain restart (seconds) instead of
# the fenced backup bracket (about a minute offline). deployment.md allows a symlink-only rollback
# exactly in this case, the nightly verified backup and WAL archive still cover the data, and the
# full path (rehearsal + verified backup) still runs for every release that adds a migration.
same_migrations() {  # $1 installed manifest, $2 candidate manifest file
  python3 - "$1" "$2" <<'PY'
import json, sys
a, b = (json.load(open(p)) for p in sys.argv[1:3])
key = lambda m: [(x["version"], x["up_sha384"], x["down_sha384"]) for x in m["migrations"]]
sys.exit(0 if key(a) == key(b) else 1)
PY
}

wait_ready() {
  for _ in $(seq 1 45); do
    curl -fsS --max-time 5 "$READYZ" >/dev/null && return 0
    sleep 2
  done
  return 1
}

# Returns 0 when it swapped (or failed and restored the old release: then it exits 70 itself),
# 1 when the fast path does not apply and publish-prod.sh must run.
fast_swap() {
  local tar_path=$1 sha=$2 before=$3
  [ ! -e "$FAST_OFF" ] || { log "fast swap disabled by $FAST_OFF"; return 1; }
  local old_dir releases new_dir stage cand
  [ -L "$CURRENT" ] || { log "$CURRENT is not a symlink; full path"; return 1; }
  old_dir=$(readlink -f "$CURRENT") || return 1
  [ -d "$old_dir" ] && [ -r "$old_dir/manifest.json" ] || { log "no installed manifest; full path"; return 1; }
  releases=$(dirname "$old_dir")
  stage=$(mktemp -d "$releases/.ci-stage.XXXXXX")
  log "fast swap: unpacking into $stage"
  tar -xf "$tar_path" -C "$stage" || { rm -rf "$stage"; die "could not unpack $tar_path" 65; }
  cand="$stage/jeeta-release"
  if ! same_migrations "$old_dir/manifest.json" "$cand/manifest.json"; then
    rm -rf "$stage"; log "release changes migrations; full path"; return 1
  fi
  log "fast swap: migrations unchanged; comparing layout with $old_dir"
  # Same shape as the installed release, so nothing upgrade.sh adds is lost by skipping it.
  local missing
  missing=$(cd "$old_dir" && find . -maxdepth 1 -mindepth 1 -printf '%f\n' | while read -r n; do [ -e "$cand/$n" ] || echo "$n"; done)
  if [ -n "$missing" ]; then
    rm -rf "$stage"; log "installed release has entries the package lacks ($(echo $missing)); full path"; return 1
  fi
  log "fast swap: verifying binary"
  local want got
  want=$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["binary_checksum"]["value"])' "$cand/manifest.json")
  got=$(sha256sum "$cand/jeeta" | cut -d' ' -f1)
  [ "$want" = "$got" ] || { rm -rf "$stage"; die "binary checksum mismatch in package" 65; }
  [ "$(tr -d '[:space:]' < "$cand/REVISION")" = "$sha" ] || { rm -rf "$stage"; die "package REVISION is not $sha" 65; }

  # The checksum says nothing of whether it runs here: a program linked against a newer glibc than
  # this host's never starts. Find out before the live one is stopped.
  "$cand/jeeta" --help >/dev/null || { rm -rf "$stage"; die "the program does not start on this host; $before stays live" 65; }

  log "fast swap: installing as release directory"
  new_dir="$releases/$sha"
  [ ! -e "$new_dir" ] || new_dir="$releases/$sha.ci-$(date -u +%Y%m%d%H%M%S)"
  chown -R --reference="$old_dir" "$cand"
  chmod --reference="$old_dir" "$cand"
  mv "$cand" "$new_dir"
  rm -rf "$stage"

  log "fast swap: $before -> $sha (no migration change), restarting $SERVICE"
  ln -sfn "$new_dir" "$CURRENT.ci-new" && mv -Tf "$CURRENT.ci-new" "$CURRENT"
  systemctl restart "$SERVICE" 9>&-
  if wait_ready && [ "$(installed_revision)" = "$sha" ]; then
    log "live: $sha (was $before) by fast swap"
    return 0
  fi
  log "new release not ready; restoring $old_dir"
  ln -sfn "$old_dir" "$CURRENT.ci-new" && mv -Tf "$CURRENT.ci-new" "$CURRENT"
  systemctl restart "$SERVICE" 9>&-
  wait_ready && die "fast swap of $sha failed readiness; $before restored and ready" 70
  die "fast swap of $sha failed and $before did not come back ready: check the host now" 70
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
    log "received and verified $size bytes"
    mv -f "$part" "$tar_path"
    trap - EXIT

    before=$(installed_revision)
    if [ "$before" = "$sha" ]; then
      log "$sha is already installed; nothing to do"
      curl -fsS --max-time 10 "$READYZ" >/dev/null || die "already installed but readyz fails" 70
      exit 0
    fi

    exec </dev/null  # the archive is read; nothing after this may wait on the ssh channel
    if fast_swap "$tar_path" "$sha" "$before"; then
      set +f; ls -1t "$STAGE_DIR"/jeeta-release-*.tar 2>/dev/null | tail -n +6 | xargs -r rm -f --
      exit 0
    fi

    log "publishing $sha over $before with $PUBLISH"
    if ! "$PUBLISH" "$sha" "$sum" "$schema" 9>&-; then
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

  legal-pages)
    [ "${#args[@]}" -eq 1 ] || die "usage: legal-pages (tar on stdin)" 64
    [ -d "$LEGAL_DIR" ] || die "$LEGAL_DIR does not exist" 66
    stage=$(mktemp -d "$LEGAL_DIR.ci.XXXXXX")
    trap 'rm -rf "$stage"' EXIT
    head -c "$((LEGAL_MAX_BYTES * 4))" > "$stage/pages.tar"
    # Exactly the known pages, plain files, nothing else.
    listing=$(tar -tvf "$stage/pages.tar") || die "not a tar archive" 65
    names=$(tar -tf "$stage/pages.tar" | sort | tr '\n' ' ')
    [ "$names" = "$(printf '%s\n' $LEGAL_PAGES | sort | tr '\n' ' ')" ] || die "archive must hold exactly: $LEGAL_PAGES (got: $names)" 65
    ! grep -qv '^-' <<<"$listing" || die "archive holds something other than plain files" 65
    tar -xf "$stage/pages.tar" -C "$stage" --no-same-owner --no-same-permissions
    changed=()
    for page in $LEGAL_PAGES; do
      [ "$(stat -c %s "$stage/$page")" -le "$LEGAL_MAX_BYTES" ] || die "$page is larger than $LEGAL_MAX_BYTES bytes" 65
      grep -qi '<html' "$stage/$page" || die "$page is not an HTML page" 65
      if ! cmp -s "$stage/$page" "$LEGAL_DIR/$page"; then
        chmod 0644 "$stage/$page"; chown root:root "$stage/$page" 2>/dev/null || true
        mv -f "$stage/$page" "$LEGAL_DIR/$page"
        changed+=("$page")
      fi
    done
    if [ "${#changed[@]}" -eq 0 ]; then log "legal pages: nothing changed"; else log "legal pages: installed ${changed[*]}"; fi
    exit 0
    ;;

  landing-pages)
    [ "${#args[@]}" -eq 1 ] || die "usage: landing-pages (tar on stdin)" 64
    if [ -z "$LANDING_DIR" ]; then
      mapfile -t found < <(find "$LANDING_ROOT" -maxdepth 5 -path '*/assets/landing.css' -printf '%h\n' | sed 's|/assets$||' | while read -r d; do [ -f "$d/index.html" ] && echo "$d"; done)
      [ "${#found[@]}" -eq 1 ] || die "expected one landing directory under $LANDING_ROOT, found ${#found[@]}: ${found[*]:-}" 66
      LANDING_DIR=${found[0]}
    fi
    [ -d "$LANDING_DIR" ] || die "$LANDING_DIR does not exist" 66
    stage=$(mktemp -d /tmp/jeeta-landing.XXXXXX)
    trap 'rm -rf "$stage"' EXIT
    head -c "$LANDING_MAX_BYTES" > "$stage/landing.tar"
    listing=$(tar -tvf "$stage/landing.tar") || die "not a complete tar archive" 65
    ! grep -qv '^-' <<<"$listing" || die "archive holds something other than plain files" 65
    names=$(tar -tf "$stage/landing.tar")
    ! grep -qvE '^(index\.html|en/index\.html|assets/[A-Za-z0-9][A-Za-z0-9._-]*\.(css|js|webp|png|woff2|txt))$' <<<"$names" || die "archive holds a file the landing page does not use" 65
    mkdir "$stage/new"
    tar -xf "$stage/landing.tar" -C "$stage/new" --no-same-owner --no-same-permissions
    for page in index.html en/index.html; do
      grep -qi '<html' "$stage/new/$page" 2>/dev/null || die "$page is missing or not an HTML page" 65
    done
    # Pictures and styles first, the pages that point at them last. Old assets stay: a page still
    # open or cached somewhere may ask for them.
    changed=0
    while read -r f; do
      cmp -s "$stage/new/$f" "$LANDING_DIR/$f" && continue
      mkdir -p "$(dirname "$LANDING_DIR/$f")"
      # Copied beside its place first, so that the swap is one rename.
      install -m 0644 "$stage/new/$f" "$LANDING_DIR/$f.new"
      mv -f "$LANDING_DIR/$f.new" "$LANDING_DIR/$f"
      changed=$((changed + 1))
    done < <(grep '^assets/' <<<"$names"; printf '%s\n' en/index.html index.html)
    chmod 0755 "$LANDING_DIR/assets" "$LANDING_DIR/en"
    log "landing pages: $changed files installed in $LANDING_DIR"
    exit 0
    ;;

  provider-apps)
    [ "${#args[@]}" -eq 1 ] || die "usage: provider-apps (NAME=value lines on stdin)" 64
    exec 9>"$LOCK"
    flock -w 3600 9 || die "another deploy held the lock for an hour" 75
    [ -f "$ENV_FILE" ] || die "$ENV_FILE does not exist" 66
    new=$(mktemp "$ENV_FILE.ci.XXXXXX")
    trap 'rm -f "$new"' EXIT
    cp -p "$ENV_FILE" "$new"
    changed=()
    while IFS= read -r line || [ -n "$line" ]; do
      [ -n "$line" ] || continue
      name=${line%%=*} value=${line#*=}
      [ "$name" != "$line" ] || die "not NAME=value: refused" 64
      case " $PROVIDER_APP_VARS " in *" $name "*) ;; *) die "refused name '$name'" 64 ;; esac
      # Client IDs and secrets are plain tokens: anything else is refused, never quoted in.
      if [ "$name" = JEETA_SENTRY_DSN ]; then
        [[ $value =~ ^https://[0-9a-f]{32}@[a-z0-9.-]+\.sentry\.io/[0-9]{1,20}$ ]] || die "$name: value is not a Sentry DSN" 65
      else
        [[ $value =~ ^[A-Za-z0-9._~+/=:-]{1,512}$ ]] || die "$name: value is not a plain token" 65
      fi
      if grep -qxF "$name=$value" "$new"; then continue; fi
      if grep -q "^$name=" "$new"; then
        python3 - "$new" "$name" "$value" <<'PY'
import sys
path, name, value = sys.argv[1:4]
lines = open(path).read().splitlines(True)
with open(path, "w") as f:
    for l in lines:
        f.write(f"{name}={value}\n" if l.startswith(name + "=") else l)
PY
      else
        [ -z "$(tail -c1 "$new")" ] || echo >> "$new"
        printf '%s=%s\n' "$name" "$value" >> "$new"
      fi
      changed+=("$name")
    done
    if [ "${#changed[@]}" -eq 0 ]; then
      log "provider apps: nothing changed"
      exit 0
    fi
    old=$(mktemp "$ENV_FILE.prev.XXXXXX")
    cp -p "$ENV_FILE" "$old"
    mv -f "$new" "$ENV_FILE"
    trap - EXIT
    log "provider apps: set ${changed[*]}; restarting $SERVICE"
    systemctl restart "$SERVICE" 9>&-
    if wait_ready; then
      rm -f "$old"
      log "provider apps: live with ${changed[*]}"
      exit 0
    fi
    log "not ready with the new provider apps; restoring the previous env file"
    mv -f "$old" "$ENV_FILE"
    systemctl restart "$SERVICE" 9>&-
    wait_ready && die "provider apps refused at boot (bad values?); previous env restored and ready" 70
    die "provider apps failed and the previous env did not come back ready: check the host now" 70
    ;;

  offsite-copy)
    [ "${#args[@]}" -eq 1 ] || die "usage: offsite-copy (key on stdin)" 64
    exec 9>"$LOCK"
    flock -w 3600 9 || die "another deploy held the lock for an hour" 75
    [ -f "$RECOVERY_ENV" ] || die "$RECOVERY_ENV does not exist" 66
    # A release from before this feature (rolled back by hand) cannot send.
    [ -x "$CURRENT/scripts/offsite-copy.sh" ] || die "the installed release has no offsite-copy.sh" 66
    key=$(head -c 100)
    [[ $key =~ ^[0-9a-f]{64}$ ]] || die "the key is not 64 hex characters" 65
    dir=$(dirname "$RECOVERY_ENV")
    stage=$(mktemp -d "$dir/.offsite.XXXXXX")
    trap 'rm -rf "$stage"' EXIT
    printf 'JEETA_OFFSITE_URL=%s\nJEETA_OFFSITE_KEY=%s\nJEETA_OFFSITE_RECIPIENT=%s\nJEETA_OFFSITE_SETTINGS=%s\n' \
      "$OFFSITE_URL" "$key" "$CURRENT/deploy/offsite-recipient.asc" "$ENV_FILE" > "$stage/offsite.env"
    printf '#!/bin/sh\nexec %s/scripts/offsite-copy.sh "$1" %s/offsite.env\n' "$CURRENT" "$dir" > "$stage/offsite-copy"
    chmod 0600 "$stage/offsite.env"; chmod 0700 "$stage/offsite-copy"
    mv -f "$stage/offsite.env" "$dir/offsite.env"; mv -f "$stage/offsite-copy" "$dir/offsite-copy"
    if ! grep -q '^JEETA_OFFSITE_HOOK=' "$RECOVERY_ENV"; then
      cp -p "$RECOVERY_ENV" "$stage/recovery.env"
      [ -z "$(tail -c1 "$stage/recovery.env")" ] || echo >> "$stage/recovery.env"
      printf 'JEETA_OFFSITE_HOOK=%s/offsite-copy\n' "$dir" >> "$stage/recovery.env"
      mv -f "$stage/recovery.env" "$RECOVERY_ENV"
    fi
    log "off-site copy: the nightly backup sends to $OFFSITE_URL"
    exit 0
    ;;

  *)
    die "refused: '${SSH_ORIGINAL_COMMAND:-}' (allowed: status | deploy <sha> <sha256> <schema> | legal-pages | landing-pages | provider-apps | offsite-copy)" 64
    ;;
esac
