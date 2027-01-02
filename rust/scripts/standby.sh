#!/usr/bin/env bash
# The second machine. Every night it opens the newest copy the store holds, the way it would have to
# if the server were gone, lets the release that made it check it, and tells the store.
# Nothing readable stays: only the encrypted parts and the release are kept between nights.
# usage: standby.sh prove <config>
set -euo pipefail
umask 077
scripts=$(cd "$(dirname "$0")" && pwd)
source "$scripts/backup.sh" --library
[[ $# == 2 && "$1" == prove ]] || fail 'usage: standby.sh prove <config>'
read_config "$2"
required JEETA_OFFSITE_URL JEETA_OFFSITE_KEY JEETA_STANDBY_DIR JEETA_STANDBY_POSTGRES
mkdir -p "$JEETA_STANDBY_DIR"
home=$(realpath "$JEETA_STANDBY_DIR")
[[ "$home" =~ ^/[a-zA-Z0-9_./-]+$ ]] || fail 'unsafe standby directory'
exec 9>"$home/lock"; flock -n 9 || fail 'already running'
open="$home/open"
# A PostgreSQL unpacked outside the system brings its own libraries.
postgres() { local tool=$1; shift; LD_LIBRARY_PATH="${JEETA_STANDBY_POSTGRES_LIBS:-}" "$JEETA_STANDBY_POSTGRES/$tool" "$@" 9>&-; }
# A Unix socket's path may not be longer than 107 characters.
socket=$(mktemp -d /tmp/jeeta-standby-XXXXXXXX)
close() {
  [[ ! -d "$open/db" ]] || postgres pg_ctl -D "$open/db" -m immediate -w stop >/dev/null 2>&1 || true
  rm -rf -- "$open"
}
trap 'close; rm -rf -- "$socket"' EXIT
trap 'exit 1' HUP INT TERM
# What a power cut may have left readable goes first. Everything readable is made in here, nowhere else.
close
mkdir "$open"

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

began=$(date +%s)
name=$(TMPDIR="$open" bash "$scripts/offsite-fetch.sh" "$2" "$open/set" 9>&-)
read_manifest "$open/set"
[[ "${manifest[source_revision]}" =~ ^[a-zA-Z0-9._-]+$ ]] || fail 'unsafe revision'
fetch_release "${manifest[source_revision]}" || fail "the release that made the copy is not here: ${manifest[source_revision]}"
binary=$(find "$home/release" -maxdepth 3 -type f -name jeeta -perm -u+x -print -quit)
[[ -n "$binary" ]] || fail 'the release has no program'
fetched=$(date +%s)

postgres initdb -D "$open/db" -U postgres -A trust --locale=C.UTF-8 --encoding=UTF8 > "$open/log" 2>&1 || fail 'PostgreSQL did not start anew'
printf "listen_addresses = ''\nunix_socket_directories = '%s'\nport = 5432\nfsync = off\n" "$socket" >> "$open/db/postgresql.conf"
postgres pg_ctl -D "$open/db" -l "$open/log" -w start >/dev/null || fail 'PostgreSQL did not start'
sql() { postgres psql -XAtq --set=ON_ERROR_STOP=1 -h "$socket" -U postgres "$@"; }
sql -d postgres -c 'create role jeeta login nosuperuser nobypassrls' -c 'create database jeeta owner jeeta'
postgres pg_restore -h "$socket" -U postgres -d jeeta --role=jeeta --no-owner --no-privileges --exit-on-error "$open/set/database.dump" 2>> "$open/log" ||
  fail 'the database did not go in'
rows=$(sql -d jeeta -c 'select count(*) from workspaces')
(( rows > 0 )) || fail 'the database came back empty'
# The release itself: every migration, each business closed off from the others, and the master key.
secret=$(sed -n 's/^JEETA_SECRET_KEY=//p' "$open/set.settings.env" | tail -1 | tr -d "\"'")
JEETA_SECRET_KEY=$secret JEETA_DATABASE_URL="postgres://jeeta@localhost/jeeta?host=$socket" "$binary" recovery-verify > "$open/said" 2>&1 9>&- ||
  fail "the release refused the copy: $(tail -1 "$open/said")"
ready=$(date +%s)

printf 'header = "authorization: Bearer %s"\n' "$JEETA_OFFSITE_KEY" > "$open/auth"
curl -fsS --http1.1 --retry 5 --max-time 60 -K "$open/auth" -X PUT "$JEETA_OFFSITE_URL/proofs/$name" -o /dev/null || fail 'the store was not told'
printf 'standby: %s opens here: %s s to bring it, %s s to open it\n' "$name" "$((fetched - began))" "$((ready - fetched))"
