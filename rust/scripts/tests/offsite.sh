#!/usr/bin/env bash
# The copy away from the server, there and back: the real scripts against the store's own Worker in
# Cloudflare's runtime (cloud/backups, `npm ci` first) and a synthetic recovery set.
set -euo pipefail
umask 077
scripts=$(cd "$(dirname "$0")/.." && pwd)
fail() { printf 'FAIL %s\n' "$*" >&2; cat "$root/out" >&2 || true; exit 1; }
pass() { printf 'PASS %s\n' "$*"; }
root=$(mktemp -d "${TMPDIR:-/tmp}/jeeta-offsite-XXXXXXXX")
worker=
stop_worker() { [[ -z "$worker" ]] || { kill "$worker" && wait "$worker" || true; worker=; } 2>/dev/null; }
trap 'stop_worker; kill ${taking:-} ${answering:-} 2>/dev/null || true; rm -rf "$root"' EXIT
serve() { # <bytes the store may hold>
  stop_worker
  MAX_BYTES=$1 node "$scripts/../cloud/backups/test/local.js" > "$root/url" & worker=$!
  for _ in $(seq 100); do [[ -s "$root/url" ]] && break; sleep 0.1; done
  printf 'JEETA_OFFSITE_URL=%s\nJEETA_OFFSITE_KEY=for-this-test-alone\nJEETA_OFFSITE_PART_BYTES=1000\nJEETA_OFFSITE_RECIPIENT=%s\nJEETA_OFFSITE_SETTINGS=%s\n' "$(cat "$root/url")" "$root/owner.pub" "$root/jeeta.env" > "$root/server.env"
  printf 'JEETA_OFFSITE_URL=%s\nJEETA_OFFSITE_KEY=for-this-test-alone\nJEETA_OFFSITE_SECRET_KEY=%s\nJEETA_OFFSITE_CACHE=%s\n' "$(cat "$root/url")" "$root/owner.key" "$root/cache" > "$root/away.env"
}
new_key() {
  rm -rf "$root/gnupg"; mkdir "$root/gnupg"
  gpg --homedir "$root/gnupg" --batch --quiet --passphrase '' --quick-generate-key "$1" future-default default never
  gpg --homedir "$root/gnupg" --batch --armor --export > "$root/$1.pub"
  gpg --homedir "$root/gnupg" --batch --armor --export-secret-keys > "$root/$1.key"
  gpgconf --homedir "$root/gnupg" --kill all
}
seal() { (source "$scripts/backup.sh" --library; inventory "$1" > "$1/SHA256SUMS"); printf 'verified\n' > "$1/COMPLETE"; }
new_key owner; new_key stranger
night="$root/20270101T020000Z-logical-aaaaaa"
mkdir -p "$night/files/one/deep" "$night/files/no files"
head -c 2500 /dev/urandom > "$night/database.dump"
head -c 3000 /dev/urandom > "$night/files/one/deep/large picture.jpg"
printf 'a secret of a customer' > "$night/files/one/note"; cp "$night/files/one/note" "$night/files/one/same"
: > "$night/files/one/empty"
printf 'format=1\n' > "$night/manifest"
(cd "$night/files"; find . -printf '%y %m %s %P\n' | LC_ALL=C sort) > "$night/files.metadata"
seal "$night"
copy() { bash "$scripts/offsite-copy.sh" "$1" "$root/server.env" > "$root/out" 2>&1; }
fetch() { rm -rf "$root/back"; bash "$scripts/offsite-fetch.sh" "$root/away.env" "$root/back" "$@" > "$root/out" 2>&1; }

printf 'JEETA_SECRET_KEY="of-this-test"\nJEETA_ALLOWED_HOSTS=jeeta.example.com,other.example.com\nJEETA_HOME_OF_TEST=%s\nJEETA_RECOVERY_STATUS_DIR=/var/lib/jeeta/recovery-status\nJEETA_WAL_ARCHIVE_DIR=/var/backups/jeeta/wal\n' "$root" > "$root/jeeta.env"
serve 1000000
copy "$night" || fail 'copy'
fetch || fail 'fetch'
diff -r "$night" "$root/back" > /dev/null || fail 'what came back differs'
cmp -s "$root/jeeta.env" "$root/back.settings.env" || fail 'the settings did not come back'
pass there_and_back
! grep -rqF 'a secret of a customer' "$root/cache" || fail 'the store holds something readable'
pass nothing_readable_leaves

second="$root/20270102T020000Z-logical-bbbbbb"
cp -a "$night" "$second"; rm "$second/COMPLETE"; printf 'new' > "$second/files/one/new"; rm "$second/files/one/same"
printf 'f 600 3 one/new\n' >> "$second/files.metadata"; seal "$second"
copy "$second" || fail 'second copy'
grep -q ' 1 of 4 files were new' "$root/out" || fail 'sent more than what was new'
fetch || fail 'second fetch'
diff -r "$second" "$root/back" > /dev/null || fail 'not the newest night'
fetch "${night##*/}" || fail 'an older night'
diff -r "$night" "$root/back" > /dev/null || fail 'the older night differs'
pass only_new_files_are_sent

mv "$root/owner.key" "$root/right.key"; cp "$root/stranger.key" "$root/owner.key"
! fetch || fail 'opened with another key'
mv "$root/right.key" "$root/owner.key"
pass another_key_opens_nothing

fetch || fail 'fetch before damage'
part=$(find "$root/cache/files" -type f | head -1); printf 'x' | dd of="$part" bs=1 seek=150 conv=notrunc status=none
! fetch || fail 'took a damaged part'
fetch || fail 'did not fetch the damaged part again'
pass a_damaged_part_is_refused

serve 5000
! copy "$night" || fail 'claimed a copy the store had no room for'
grep -q 'make room there' "$root/out" || fail 'did not say what to do'
! fetch || fail 'an unfinished copy was taken for a whole one'
pass a_full_store_is_told

serve 1000000
printf 'changed' >> "$night/database.dump"
! copy "$night" || fail 'sent a set that does not verify'
pass a_broken_set_is_not_sent

# The second machine: the real script and a real PostgreSQL; only the release's own check is played.
bin=$(ls -d /usr/lib/postgresql/16/bin)
[[ "$EUID" != 0 ]] || fail 'PostgreSQL does not run as root: run this as another user'
pg="$root/pg"; mkdir "$root/sock"
"$bin/initdb" -D "$pg" -U postgres -A trust --locale=C.UTF-8 > /dev/null
"$bin/pg_ctl" -D "$pg" -o "-c listen_addresses='' -k $root/sock" -l "$root/pg.log" -w start > /dev/null
"$bin/psql" -q -h "$root/sock" -U postgres -c 'create table workspaces (name text)' -c "insert into workspaces values ('one')"
"$bin/pg_dump" -Fc -h "$root/sock" -U postgres > "$root/one.dump"
"$bin/pg_ctl" -D "$pg" -m immediate -w stop > /dev/null
third="$root/20270103T020000Z-logical-cccccc"
cp -a "$second" "$third"; rm "$third/COMPLETE"; cp "$root/one.dump" "$third/database.dump"
printf '1\n2\n' > "$third/schema.versions"
printf 'format=1\nkind=logical\nsource_revision=abc\nsource_id=a\nmaster_key_id=k\nstarted_at=2027-01-03T02:00:00Z\ncompleted_at=2027-01-03T02:01:00Z\nschema_version=2\n' > "$third/manifest"
seal "$third"
home="$root/standby"; mkdir -p "$home/release/bin" "$home/release/migrations"
printf 'other\n' > "$home/release/REVISION"; touch "$home/release/migrations/0001_a.up.sql"
cat > "$home/release/bin/jeeta" <<'JEETA'
#!/bin/sh
[ "$1" = recovery-verify ] && [ "$JEETA_SECRET_KEY" = of-this-test ] && [ -n "$JEETA_DATABASE_URL" ] && echo 'recovery: passed'
JEETA
chmod +x "$home/release/bin/jeeta"
{ cat "$root/away.env"; printf 'JEETA_STANDBY_DIR=%s\nJEETA_STANDBY_POSTGRES=%s\n' "$home" "$bin"; } > "$root/standby.env"
prove() { bash "$scripts/standby.sh" prove "$root/standby.env" > "$root/out" 2>&1; }
nothing_readable() { [[ ! -e "$home/open" ]] || fail 'something readable stayed'; }
mkdir "$root/status"
told() { JEETA_RECOVERY_STATUS_DIR="$root/status" JEETA_STATUS_GROUP=$(id -gn) copy "$1"; }
told "$third" || fail 'third copy'
[[ ! -e "$root/status/restore-status.json" ]] || fail 'a proof nobody gave'
! prove || fail 'took a release that did not make the copy'
nothing_readable
grep -q 'release that made the copy is not here: abc' "$root/out" || fail 'did not say which release'
# The server answers with the release that made the copy, not with the one it runs now.
mkdir -p "$root/server/releases" "$root/path"; cp -a "$home/release" "$root/server/releases/now"
cp -a "$home/release" "$root/server/releases/made-it"; printf 'abc\n' > "$root/server/releases/made-it/REVISION"
ln -s releases/now "$root/server/current"
cat > "$root/path/ssh" <<SSH
#!/bin/bash
while [[ "\$1" == -o ]]; do shift 2; done
shift; exec bash -c "\${*//\/opt\/jeeta/$root/server}"
SSH
chmod +x "$root/path/ssh"; printf 'JEETA_STANDBY_SERVER=server\n' >> "$root/standby.env"; PATH="$root/path:$PATH"
# What a power cut left goes.
mkdir -p "$home/open/left"
prove || fail 'prove'
grep -q "^standby: ${third##*/} opens here" "$root/out" || fail 'did not say what it opened'
nothing_readable
told "$third" || fail 'copy after the proof'
grep -qE '^\{"proven_at":"20[0-9-]{8}T[0-9:]{8}Z"\}$' "$root/status/restore-status.json" || fail 'the server did not hear of the proof'
pass the_second_machine_opens_the_copy
# The day the server is gone. Jeeta and the tunnel are played; the order of things is real.
cat > "$root/server/releases/made-it/bin/jeeta" <<'JEETA'
#!/bin/bash
case "$1" in
  recovery-verify) echo 'recovery: passed';;
  serve)
    [[ -z "${JEETA_RECOVERY_STATUS_DIR:-}${JEETA_WAL_ARCHIVE_DIR:-}" ]] || { echo "looks for the server's folders"; exit 1; }
    printf 'jobs=%s secret=%s files=%s url=%s\n' "$JEETA_JOBS_ENABLED" "$JEETA_SECRET_KEY" "$(ls "$JEETA_FILES_DIR" | wc -l)" "$JEETA_DATABASE_URL" >> "$JEETA_HOME_OF_TEST/served"
    exec python3 -c 'import http.server,os
class A(http.server.BaseHTTPRequestHandler):
  def do_GET(s): s.send_response(200 if s.headers["Host"]=="jeeta.example.com" else 400); s.end_headers()
h,p=os.environ["JEETA_BIND"].split(":"); http.server.HTTPServer((h,int(p)),A).serve_forever()';;
esac
JEETA
cp "$root/server/releases/made-it/bin/jeeta" "$home/release/bin/jeeta"
printf '#!/bin/sh\necho "$TUNNEL_TOKEN $*" > "%s/tunnel"; exec sleep 600\n' "$root" > "$root/path/cloudflared"; chmod +x "$root/path/cloudflared"
printf 'of-the-tunnel\n' > "$root/tunnel.token"
port=$((20000 + RANDOM % 9000))
{ printf 'JEETA_STANDBY_PORT=%s\nJEETA_STANDBY_PUBLIC_URL=http://127.0.0.1:%s\n' "$port" "$port"
  printf 'JEETA_STANDBY_TUNNEL_TOKEN=%s\nJEETA_STANDBY_CLOUDFLARED=%s\n' "$root/tunnel.token" "$root/path/cloudflared"; } >> "$root/standby.env"
bash "$scripts/standby.sh" drill "$root/standby.env" > "$root/out" 2>&1 || { cat "$root/out"; fail 'drill'; }
grep -q '^jobs=false secret=of-this-test ' "$root/served" || fail 'a drill with jobs on, or without the key'
[[ ! -e "$root/tunnel" ]] || fail 'a drill opened the way in'
nothing_readable
pass a_drill_starts_jeeta_and_leaves_nothing
take_over() { bash "$scripts/standby.sh" take-over "$root/standby.env" > "$root/out" 2>&1 & taking=$!; for _ in $(seq 60); do [[ ! -e "$root/tunnel" ]] || return 0; kill -0 "$taking" 2>/dev/null || return 1; sleep 0.5; done; return 1; }
take_over || { cat "$root/out"; fail 'take over'; }
tail -1 "$root/served" | grep -q '^jobs=true ' || fail 'took over without jobs'
grep -q '^of-the-tunnel tunnel ' "$root/tunnel" || fail 'the tunnel has not its token'
! bash "$scripts/standby.sh" take-over "$root/standby.env" > "$root/again" 2>&1 || fail 'took over twice'
"$bin/psql" -q -h "$(ls -d /tmp/jeeta-standby-*/ | head -1)" -U postgres -d jeeta -c "insert into workspaces values ('two')"
kill "$taking"; wait "$taking" || true; rm "$root/tunnel"
take_over || { cat "$root/out"; fail 'take over again'; }
[[ "$("$bin/psql" -Atq -h "$(ls -d /tmp/jeeta-standby-*/ | head -1)" -U postgres -d jeeta -c 'select count(*) from workspaces')" == 2 ]] || fail 'lost what came in after the take-over'
kill "$taking"; wait "$taking" || true
pass the_second_machine_takes_over_and_keeps_what_came_in
bash "$scripts/standby.sh" hand-back "$root/standby.env" > "$root/out" 2>&1 || { cat "$root/out"; fail 'hand back'; }
"$bin/pg_restore" -a -f - "$home"/returned-*/back.dump | grep -qx two || fail 'the dump for the server lacks what came in'
[[ ! -e "$home/live" ]] || fail 'the next take-over would start from old records'
pass what_came_in_goes_back_to_the_server
python3 -m http.server "$port" --bind 127.0.0.1 -d "$(mkdir -p "$root/www"; : > "$root/www/readyz"; echo "$root/www")" > /dev/null 2>&1 & answering=$!; sleep 1
! bash "$scripts/standby.sh" take-over "$root/standby.env" > "$root/out" 2>&1 || fail 'took over from a server that answers'
grep -q 'the server still answers' "$root/out" || fail 'did not say the server answers'
kill "$answering"
pass a_server_that_answers_is_not_taken_over
printf '#!/bin/sh\necho "recovery: canary_failed"; exit 1\n' > "$home/release/bin/jeeta"
! prove || fail 'called a refused copy good'
grep -q canary_failed "$root/out" || fail 'did not say why'
nothing_readable
pass a_copy_the_release_refuses_is_told
