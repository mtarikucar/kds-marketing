#!/usr/bin/env bash
# Sends one verified recovery set to the store away from this server (cloud/backups), encrypted for
# a key this server does not have. Succeeds only once the store holds the whole set.
# usage: offsite-copy.sh <recovery-set> <config>
set -euo pipefail
umask 077
source "$(dirname "$0")/backup.sh" --library
[[ $# == 2 ]] || fail 'usage: offsite-copy.sh <recovery-set> <config>'
set_dir=$(realpath "$1")
read_config "$2"
required JEETA_OFFSITE_URL JEETA_OFFSITE_KEY JEETA_OFFSITE_RECIPIENT
[[ -s "$JEETA_OFFSITE_RECIPIENT" ]] || fail 'recipient key missing'
part_bytes=${JEETA_OFFSITE_PART_BYTES:-64000000}
name=${set_dir##*/}
[[ "$name" =~ ^[A-Za-z0-9_-]{1,100}$ ]] || fail 'unsafe set name'
[[ -f "$set_dir/COMPLETE" && ! -e "$set_dir/FAILED" ]] || fail 'not a complete set'
verify_set "$set_dir"
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
trap 'exit 1' HUP INT TERM
mkdir "$work/gnupg"
printf 'authorization: Bearer %s\n' "$JEETA_OFFSITE_KEY" > "$work/auth"
store() { # <file for the answer> <curl arguments>
  local answer=$1; shift
  curl -sS --fail-with-body --http1.1 --retry 5 --retry-connrefused --connect-timeout 20 --max-time 900 -H "@$work/auth" -o "$answer" "$@" ||
    { head -c 500 "$answer" >&2 || true; fail 'the store did not take the copy'; }
}
# A file goes in parts, each encrypted by itself: a part from an earlier, broken-off run still fits.
send() { # <file> <name in the store>
  local size parts i
  size=$(stat -c %s "$1")
  parts=$(( size == 0 ? 1 : (size + part_bytes - 1) / part_bytes ))
  for ((i = 1; i <= parts; i++)); do
    dd if="$1" bs=1M iflag=skip_bytes,count_bytes skip=$(( (i - 1) * part_bytes )) count="$part_bytes" status=none |
      gpg --batch --quiet --no-options --homedir "$work/gnupg" --trust-model always --compress-level 0 \
        --recipient-file "$JEETA_OFFSITE_RECIPIENT" --encrypt > "$work/part"
    store "$work/said" -T "$work/part" -H "x-sha256: $(sha256sum "$work/part" | cut -d' ' -f1)" "$JEETA_OFFSITE_URL/$2/$i-$parts"
  done
}
# The files of the businesses, each sent once and named by its content.
declare -A path_of=()
while read -r sha path; do
  [[ "$sha" != \\* ]] || fail 'file name with special characters'
  [[ "$path" != ./files/* ]] || path_of[$sha]=$path
done < "$set_dir/SHA256SUMS"
printf '%s\n' "${!path_of[@]}" | sed '/^$/d' > "$work/wanted"
# Asked until the store has every file and has lengthened the time of all of them.
sent=0
for ((round = 0; round < 200; round++)); do
  store "$work/answer" --data-binary "@$work/wanted" "$JEETA_OFFSITE_URL/files"
  mapfile -t missing < <(sed -n 's/^missing //p' "$work/answer")
  if (( ${#missing[@]} == 0 )) && ! grep -qx more "$work/answer"; then break; fi
  for sha in "${missing[@]}"; do send "$set_dir/${path_of[$sha]}" "files/$sha"; sent=$((sent + 1)); done
done
(( round < 200 )) || fail 'the store never held every file'
# The rest of the set goes last, so that a set the store has is a whole one.
# The server's own settings go along: without the key in them nobody opens the connections again.
settings=()
if [[ -n "${JEETA_OFFSITE_SETTINGS:-}" ]]; then
  [[ -f "$JEETA_OFFSITE_SETTINGS" && ! -L "$JEETA_OFFSITE_SETTINGS" ]] || fail 'settings file missing'
  settings=(--transform "s|^${JEETA_OFFSITE_SETTINGS##*/}\$|settings.env|" -C "$(dirname "$JEETA_OFFSITE_SETTINGS")" "${JEETA_OFFSITE_SETTINGS##*/}")
fi
tar -C "$set_dir" --sort=name --exclude=./files -cf "$work/set.tar" . "${settings[@]}"
send "$work/set.tar" "sets/$name"
rm "$work/set.tar"
store "$work/sets" "$JEETA_OFFSITE_URL/sets"
grep -q "^$name " "$work/sets" || fail 'the store does not hold the set'
printf 'recovery: off-site copy %s is whole, %s of %s files were new\n' "$name" "$sent" "${#path_of[@]}" >&2
# When a copy last opened on the second machine (standby.sh), for the health answer. The copy is safe by now.
newest_proof() {
  [[ -n "${JEETA_RECOVERY_STATUS_DIR:-}" ]] || return 0
  local at
  at=$(curl -fsS --http1.1 --connect-timeout 20 --max-time 60 -H "@$work/auth" "$JEETA_OFFSITE_URL/proofs" | tail -1 | cut -d' ' -f2)
  [[ "$at" =~ ^[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}:[0-9]{2}Z$ ]] || return 0
  stage_status restore-status proven_at "$at"
  mv -f "$status_tmp" "$JEETA_RECOVERY_STATUS_DIR/restore-status.json"
}
(newest_proof) || printf 'recovery: the last proof of a copy was not read\n' >&2
