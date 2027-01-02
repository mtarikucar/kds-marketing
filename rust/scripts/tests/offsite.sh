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
trap 'stop_worker; rm -rf "$root"' EXIT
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

printf 'JEETA_SECRET_KEY=of-this-test\n' > "$root/jeeta.env"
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

serve 15000
! copy "$night" || fail 'claimed a copy the store had no room for'
curl -fsS -H 'authorization: Bearer for-this-test-alone' "$(cat "$root/url")/sets" > "$root/sets"
grep -q "${night##*/}" "$root/sets" || fail 'the database did not go first'
! fetch || fail 'an unfinished copy was taken for a whole one'
pass a_full_store_is_told

serve 1000000
printf 'changed' >> "$night/database.dump"
! copy "$night" || fail 'sent a set that does not verify'
pass a_broken_set_is_not_sent
