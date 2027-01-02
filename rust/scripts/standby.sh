#!/usr/bin/env bash
# The second machine.
# prove: every night it opens the newest copy the store holds, the way it would have to if the server
# were gone, lets the release that made it check it, and tells the store. Nothing readable stays: only
# the encrypted parts and the release are kept between nights.
# take-over: a person's command for the day the server is gone. It opens the newest copy for good and
# runs Jeeta on it until it is stopped; whatever came in after that copy is missing. Started again, it
# goes on with what it has.
# drill: a take-over that talks to nobody: no jobs, and everything readable goes afterwards.
# usage: standby.sh prove|drill|take-over <config>
set -euo pipefail
umask 077
scripts=$(cd "$(dirname "$0")" && pwd)
source "$scripts/backup.sh" --library
[[ $# == 2 && "$1" =~ ^(prove|drill|take-over)$ ]] || fail 'usage: standby.sh prove|drill|take-over <config>'
mode=$1 config=$2
read_config "$config"
required JEETA_OFFSITE_URL JEETA_OFFSITE_KEY JEETA_STANDBY_DIR JEETA_STANDBY_POSTGRES
mkdir -p "$JEETA_STANDBY_DIR"
home=$(realpath "$JEETA_STANDBY_DIR")
[[ "$home" =~ ^/[a-zA-Z0-9_./-]+$ ]] || fail 'unsafe standby directory'
exec 9>"$home/lock"; flock -n 9 || fail 'already running'
open="$home/open"
[[ "$mode" != take-over ]] || open="$home/live"
# A PostgreSQL unpacked outside the system brings its own libraries.
postgres() { local tool=$1; shift; LD_LIBRARY_PATH="${JEETA_STANDBY_POSTGRES_LIBS:-}" "$JEETA_STANDBY_POSTGRES/$tool" "$@" 9>&-; }
# A Unix socket's path may not be longer than 107 characters.
socket=$(mktemp -d /tmp/jeeta-standby-XXXXXXXX)
close() {
  [[ -z "${running:-}" ]] || { kill $running 2>/dev/null || true; wait $running 2>/dev/null || true; }
  [[ ! -d "$open/db" ]] || postgres pg_ctl -D "$open/db" -m fast -w stop >/dev/null 2>&1 || true
  # What Jeeta has served from is the only place the newest records are.
  [[ -e "$open/SERVING" ]] || rm -rf -- "$open"
}
trap 'close; rm -rf -- "$socket"' EXIT
trap 'exit 1' HUP INT TERM
# What a power cut may have left readable goes first. Everything readable is made in here, nowhere else.
close
[[ -e "$open/SERVING" ]] || mkdir "$open"

# The release that made the copy: a newer one refuses a database it has not migrated yet.
fetch_release() { # <revision>
  [[ "$1" != "$(cat "$home/release/REVISION" 2>/dev/null)" ]] || return 0
  [[ -n "${JEETA_STANDBY_SERVER:-}" ]] || return 1
  local there
  there=$(ssh -o BatchMode=yes -o ConnectTimeout=20 "$JEETA_STANDBY_SERVER" \
    "grep -lxF '$1' \"\$(dirname \"\$(readlink -f /opt/jeeta/current)\")\"/*/REVISION | head -1" 9>&-) || return 1
  [[ "$there" =~ ^/[a-zA-Z0-9_./-]+/REVISION$ ]] || return 1
  rm -rf -- "$home/release.new"; mkdir "$home/release.new"
  ssh -o BatchMode=yes -o ConnectTimeout=20 "$JEETA_STANDBY_SERVER" tar -C "${there%/REVISION}" -cf - . 9>&- |
    tar -C "$home/release.new" --no-same-owner -xf - || return 1
  [[ "$(cat "$home/release.new/REVISION")" == "$1" ]] || return 1
  rm -rf -- "$home/release"; mv "$home/release.new" "$home/release"
}

bring() {
  began=$(date +%s)
  name=$(TMPDIR="$open" bash "$scripts/offsite-fetch.sh" "$config" "$open/set" 9>&-)
  read_manifest "$open/set"
  [[ "${manifest[source_revision]}" =~ ^[a-zA-Z0-9._-]+$ ]] || fail 'unsafe revision'
  fetch_release "${manifest[source_revision]}" || fail "the release that made the copy is not here: ${manifest[source_revision]}"
  binary=$(find "$home/release" -maxdepth 3 -type f -name jeeta -perm -u+x -print -quit)
  [[ -n "$binary" ]] || fail 'the release has no program'
  fetched=$(date +%s)

  # Written through to the disk only where the records will stay.
  fsync=off; [[ "$mode" != take-over ]] || fsync=on
  postgres initdb -D "$open/db" -U postgres -A trust --locale=C.UTF-8 --encoding=UTF8 > "$open/log" 2>&1 || fail 'PostgreSQL did not start anew'
  printf "listen_addresses = ''\nunix_socket_directories = '%s'\nport = 5432\nfsync = %s\n" "$socket" "$fsync" >> "$open/db/postgresql.conf"
  postgres pg_ctl -D "$open/db" -l "$open/log" -w start >/dev/null || fail 'PostgreSQL did not start'
  sql() { postgres psql -XAtq --set=ON_ERROR_STOP=1 -h "$socket" -U postgres "$@"; }
  sql -d postgres -c 'create role jeeta login nosuperuser nobypassrls' -c 'create database jeeta owner jeeta'
  postgres pg_restore -h "$socket" -U postgres -d jeeta --role=jeeta --no-owner --no-privileges --exit-on-error "$open/set/database.dump" 2>> "$open/log" ||
    fail 'the database did not go in'
  rows=$(sql -d jeeta -c 'select count(*) from workspaces')
  (( rows > 0 )) || fail 'the database came back empty'
  # The release itself: every migration, each business closed off from the others, and the master key.
  secret=$(setting JEETA_SECRET_KEY)
  JEETA_SECRET_KEY=$secret JEETA_DATABASE_URL="postgres://jeeta@localhost/jeeta?host=$socket" "$binary" recovery-verify > "$open/said" 2>&1 9>&- ||
    fail "the release refused the copy: $(tail -1 "$open/said")"
  ready=$(date +%s)
}

# What it served from before it was stopped, with the newest records in it.
again() {
  began=$(date +%s)
  name=$(cat "$open/SERVING")
  printf "unix_socket_directories = '%s'\n" "$socket" >> "$open/db/postgresql.conf"
  postgres pg_ctl -D "$open/db" -l "$open/log" -w start >/dev/null || fail 'PostgreSQL did not start'
}
# A setting as systemd reads it: quotes around a value are not part of it.
setting() { sed -n "s/^$1=//p" "$open/set.settings.env" | tail -1 | sed -E "s/^([\"'])(.*)\\1\$/\\2/"; }

# Jeeta itself on the opened copy, with the server's own settings but this machine's places.
jeeta() { # <jobs: true or false>
  local key; local -a settings=()
  while read -r key; do settings+=("$key=$(setting "$key")"); done < <(sed -nE 's/^([A-Z_0-9]+)=..*/\1/p' "$open/set.settings.env")
  (cd "$open" && exec env -i PATH="$PATH" "${settings[@]}" JEETA_DATABASE_URL="postgres://jeeta@localhost/jeeta?host=$socket" \
    JEETA_FILES_DIR="$open/set/files" JEETA_PANEL_DIR="$(dirname "$binary")/panel" JEETA_BIND="127.0.0.1:$port" \
    JEETA_RECOVERY_STATUS_DIR= JEETA_JOBS_ENABLED="$1" "$binary" serve 9>&-) >> "$open/log" 2>&1 &
  running=$!
  local i
  for ((i = 0; i < 120; i++)); do
    kill -0 "$running" 2>/dev/null || break
    ! curl -fsS --max-time 5 -H "Host: $public" "http://127.0.0.1:$port/readyz" -o /dev/null 2>/dev/null || return 0
    sleep 1
  done
  fail "Jeeta did not start: $(tail -1 "$open/log")"
}
port=${JEETA_STANDBY_PORT:-8090}

if [[ "$mode" == take-over ]]; then
  required JEETA_STANDBY_PUBLIC_URL JEETA_STANDBY_TUNNEL_TOKEN JEETA_STANDBY_CLOUDFLARED
  # Two of them would answer the same customers twice.
  ! curl -fsS --retry 2 --max-time 20 "$JEETA_STANDBY_PUBLIC_URL/readyz" -o /dev/null 2>/dev/null || fail 'the server still answers'
fi
if [[ -e "$open/SERVING" ]]; then again; else bring; fi
if [[ "$mode" != prove ]]; then
  public=$(setting JEETA_ALLOWED_HOSTS); public=${public%%,*}
  if [[ "$mode" == take-over ]]; then
    # Its own release: the next night brings another one to the usual place.
    [[ -e "$open/release" ]] || cp -a "$home/release" "$open/release"
    printf '%s\n' "$name" > "$open/SERVING"
    binary=$(find "$open/release" -maxdepth 3 -type f -name jeeta -perm -u+x -print -quit)
  fi
  jeeta "$([[ "$mode" == drill ]] && echo false || echo true)"
  printf 'standby: Jeeta answers here with the copy %s, %s s after the command\n' "$name" "$(($(date +%s) - began))"
  # A drill is over here, or stays behind the tunnel for a while, to try the way to it too.
  [[ "$mode" != drill || -n "${JEETA_STANDBY_DRILL_SECONDS:-}" ]] || exit 0
  # The way in from outside: no port of this machine is opened.
  TUNNEL_TOKEN=$(cat "$JEETA_STANDBY_TUNNEL_TOKEN") "$JEETA_STANDBY_CLOUDFLARED" tunnel --no-autoupdate run 9>&- >> "$open/log" 2>&1 &
  running+=" $!"
  [[ "$mode" != drill ]] || { sleep "$JEETA_STANDBY_DRILL_SECONDS"; exit 0; }
  wait -n $running || true
  fail "stopped: $(tail -1 "$open/log")"
fi

printf 'header = "authorization: Bearer %s"\n' "$JEETA_OFFSITE_KEY" > "$open/auth"
curl -fsS --http1.1 --retry 5 --max-time 60 -K "$open/auth" -X PUT "$JEETA_OFFSITE_URL/proofs/$name" -o /dev/null || fail 'the store was not told'
printf 'standby: %s opens here: %s s to bring it, %s s to open it\n' "$name" "$((fetched - began))" "$((ready - fetched))"
