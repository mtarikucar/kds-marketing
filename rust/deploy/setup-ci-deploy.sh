#!/usr/bin/env bash
# One-time setup of automatic production deploys from GitHub Actions. Run it yourself, on a
# computer where `ssh jeeta` reaches the production host as root:
#
#   bash rust/deploy/setup-ci-deploy.sh            # host alias defaults to "jeeta"
#
# What it does, in order:
#   1. creates a NEW ed25519 key pair in a temporary directory (never the computer's own keys);
#   2. installs rust/deploy/ci-deploy.sh on the host as /usr/local/sbin/jeeta-ci-deploy;
#   3. adds the public key to /root/.ssh/authorized_keys with command="...jeeta-ci-deploy",restrict,
#      so that key can only ask for `status` or `deploy` and nothing else (no shell, no forwarding);
#   4. checks the key works by asking `status`;
#   5. stores the private key and the host key as repository secrets JEETA_DEPLOY_SSH_KEY and
#      JEETA_DEPLOY_KNOWN_HOSTS with `gh secret set` (or prints how to add them by hand);
#   6. deletes the temporary private key.
# Running it again replaces the previous CI key (old line removed, new one added).
set -euo pipefail

HOST_ALIAS=${1:-jeeta}
REPO=${JEETA_REPO:-mtarikucar/kds-marketing}
here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
wrapper="$here/ci-deploy.sh"
[ -r "$wrapper" ] || { echo "ci-deploy.sh not found next to this script" >&2; exit 1; }

host=$(ssh -G "$HOST_ALIAS" | awk '/^hostname /{print $2}')
port=$(ssh -G "$HOST_ALIAS" | awk '/^port /{print $2}')
echo "Host: $HOST_ALIAS -> $host:$port"

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
ssh-keygen -q -t ed25519 -N '' -C jeeta-ci-deploy -f "$tmp/key"
pub=$(cat "$tmp/key.pub")

echo "Installing the deploy command and the restricted key on the host..."
ssh "$HOST_ALIAS" 'set -eu; f=/usr/local/sbin/jeeta-ci-deploy; cat > "$f.new"; chown root:root "$f.new"; chmod 0750 "$f.new"; mv "$f.new" "$f"' < "$wrapper"
printf '%s\n' "$pub" | ssh "$HOST_ALIAS" '
  set -eu
  read -r pub
  mkdir -p /root/.ssh && chmod 700 /root/.ssh
  touch /root/.ssh/authorized_keys && chmod 600 /root/.ssh/authorized_keys
  cp -p /root/.ssh/authorized_keys /root/.ssh/authorized_keys.bak-ci-deploy
  grep -v " jeeta-ci-deploy$" /root/.ssh/authorized_keys > /root/.ssh/authorized_keys.new || true
  printf "command=\"/usr/local/sbin/jeeta-ci-deploy\",restrict %s\n" "$pub" >> /root/.ssh/authorized_keys.new
  chmod 600 /root/.ssh/authorized_keys.new
  mv /root/.ssh/authorized_keys.new /root/.ssh/authorized_keys
'

ssh-keyscan -p "$port" -t ed25519 "$host" 2>/dev/null > "$tmp/known_hosts"
[ -s "$tmp/known_hosts" ] || { echo "could not read the host key of $host" >&2; exit 1; }

echo "Checking the new key (it may only ask for status)..."
installed=$(ssh -i "$tmp/key" -o IdentitiesOnly=yes -o UserKnownHostsFile="$tmp/known_hosts" \
  -o BatchMode=yes -p "$port" "root@$host" status)
echo "Installed revision on the host: $installed"
if ssh -i "$tmp/key" -o IdentitiesOnly=yes -o UserKnownHostsFile="$tmp/known_hosts" \
     -o BatchMode=yes -p "$port" "root@$host" id >/dev/null 2>&1; then
  echo "ERROR: the key ran an arbitrary command; the restriction is not in effect" >&2
  exit 1
fi
echo "Restriction confirmed: other commands are refused."

if command -v gh >/dev/null && gh auth status >/dev/null 2>&1; then
  gh secret set JEETA_DEPLOY_SSH_KEY --repo "$REPO" < "$tmp/key"
  gh secret set JEETA_DEPLOY_KNOWN_HOSTS --repo "$REPO" < "$tmp/known_hosts"
  printf '%s:%s\n' "$host" "$port" | gh secret set JEETA_DEPLOY_HOST --repo "$REPO"
  echo "Secrets stored in $REPO. Done."
else
  out="$HOME/jeeta-ci-deploy-secrets.txt"
  {
    echo "Add these three at https://github.com/$REPO/settings/secrets/actions/new, then delete this file."
    echo; echo "== JEETA_DEPLOY_HOST =="; echo "$host:$port"
    echo; echo "== JEETA_DEPLOY_KNOWN_HOSTS =="; cat "$tmp/known_hosts"
    echo; echo "== JEETA_DEPLOY_SSH_KEY =="; cat "$tmp/key"
  } > "$out"
  chmod 600 "$out"
  echo "gh is not signed in here. The three secret values are in $out (readable only by you)."
fi
