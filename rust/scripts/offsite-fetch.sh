#!/usr/bin/env bash
# Brings a recovery set back from the store away from the server, opens it with the private key and
# proves it whole. Run it where that key is, never on the server.
# usage: offsite-fetch.sh <config> <empty-target-directory> [set name]    (the newest set by default)
set -euo pipefail
umask 077
source "$(dirname "$0")/backup.sh" --library
[[ $# == 2 || $# == 3 ]] || fail 'usage: offsite-fetch.sh <config> <empty-target-directory> [set name]'
read_config "$1"
required JEETA_OFFSITE_URL JEETA_OFFSITE_KEY JEETA_OFFSITE_SECRET_KEY JEETA_OFFSITE_CACHE
private_file "$JEETA_OFFSITE_SECRET_KEY"
mkdir -p "$2" "$JEETA_OFFSITE_CACHE"
target=$(realpath "$2"); cache=$(realpath "$JEETA_OFFSITE_CACHE")
[[ -z "$(ls -A "$target")" ]] || fail 'target is not empty'
work=$(mktemp -d)
trap 'gpgconf --homedir "$work/gnupg" --kill all >/dev/null 2>&1 || true; rm -rf -- "$work"' EXIT
trap 'exit 1' HUP INT TERM
mkdir "$work/gnupg"
gpg --batch --quiet --no-options --homedir "$work/gnupg" --import "$JEETA_OFFSITE_SECRET_KEY"
printf 'authorization: Bearer %s\n' "$JEETA_OFFSITE_KEY" > "$work/auth"
store() { curl -fsS --http1.1 --retry 5 --retry-connrefused --connect-timeout 20 --max-time 900 -H "@$work/auth" "$@"; }
# The encrypted parts stay in the cache, so that a night brings down only what is new.
bring() { # <name in the store> <parts> <file>
  local i part
  mkdir -p "$(dirname "$3")" "$cache/$1"
  : > "$3"
  for ((i = 1; i <= $2; i++)); do
    part="$cache/$1/$i-$2"
    if [[ ! -s "$part" ]]; then store -o "$part.new" "$JEETA_OFFSITE_URL/$1/$i-$2"; mv -f "$part.new" "$part"; fi
    gpg --batch --quiet --no-options --homedir "$work/gnupg" --decrypt "$part" >> "$3" || { rm -f "$part"; fail 'a part does not open with this key'; }
  done
}
store -o "$work/sets" "$JEETA_OFFSITE_URL/sets"
name=${3:-$(tail -1 "$work/sets" | cut -d' ' -f1)}
parts=$(awk -v name="$name" '$1 == name { print $2 }' "$work/sets")
[[ "$name" =~ ^[A-Za-z0-9_-]{1,100}$ && "$parts" =~ ^[0-9]+$ ]] || fail 'the store holds no such whole set'
bring "sets/$name" "$parts" "$work/set.tar"
tar -C "$target" --no-same-owner -xf "$work/set.tar"
# The server's settings belong beside the set, not in it.
if [[ -e "$target/settings.env" ]]; then mv -f "$target/settings.env" "$target.settings.env"; fi
mkdir "$target/files"
# The folders, empty ones too, before the files in them.
while read -r type _ _ path; do
  [[ "$type" != d || -z "$path" ]] || mkdir -p "$target/files/$path"
done < "$target/files.metadata"
{ grep -F '  ./files/' "$target/SHA256SUMS" || true; } > "$work/files"
! grep -qE '(^\\)|(/\.\.?/)' < <(sed 's|  \./|  |' "$work/files") || fail 'unsafe file name'
cut -d' ' -f1 "$work/files" | sort -u > "$work/wanted"
store -o "$work/answer" --data-binary "@$work/wanted" "$JEETA_OFFSITE_URL/files"
declare -A parts_of=()
while read -r state sha count; do
  case "$state" in have) parts_of[$sha]=$count ;; missing) fail 'the store lacks a file of this set' ;; esac
done < "$work/answer"
while read -r sha path; do bring "files/$sha" "${parts_of[$sha]}" "$target/$path"; done < "$work/files"
verify_set "$target"
# Whole and proven: the cache keeps this night's parts and no others.
for old in "$cache"/sets/*/ "$cache"/files/*/; do
  [[ -d "$old" ]] || continue
  old=${old%/}
  [[ "$old" == "$cache/sets/$name" ]] || grep -qx "${old##*/}" "$work/wanted" || rm -rf -- "$old"
done
printf '%s\n' "$name"
