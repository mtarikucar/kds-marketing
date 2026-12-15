#!/usr/bin/env bash
# Installs the Jeeta device bridge as a service that starts with the computer and restarts on
# its own (docs/operations/device-bridge.md §5). Run it as yourself (not with sudo) in the folder
# that holds jeeta-device-bridge:
#
#   bash install-linux.sh             install or update, then start
#   bash install-linux.sh --uninstall stop and remove the service (keeps ~/.local/share/jeeta)
#
# It asks for your password once (sudo) for three system steps: installing adb when missing,
# a udev rule that lets your user reach a phone's USB debugging without a desktop session, and
# lingering, so your user services start at boot before you log in.
set -euo pipefail

unit=jeeta-device-bridge.service
dest="$HOME/.local/share/jeeta"
unit_dir="$HOME/.config/systemd/user"
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

if [ "$(id -u)" -eq 0 ]; then
  echo "Run this as your own user, not root or sudo: adb must use your key." >&2
  exit 1
fi

if [ "${1:-}" = "--uninstall" ]; then
  systemctl --user disable --now "$unit" 2>/dev/null || true
  rm -f "$unit_dir/$unit"
  systemctl --user daemon-reload
  echo "Removed. The program and configuration stay in $dest."
  exit 0
fi

# The configuration is optional: without one, the bridge makes its own key and shows a pairing
# code (printed below) to type in Jeeta. A jeeta-device-bridge.toml put next to this script (a key
# issued in the panel) is used as it is.
if [ ! -f "$here/jeeta-device-bridge" ] && [ ! -f "$dest/jeeta-device-bridge" ]; then
  echo "Missing jeeta-device-bridge: put it next to this script." >&2
  exit 1
fi

if ! command -v adb >/dev/null 2>&1; then
  sudo apt-get install -y adb
fi

# adb's USB interface (class ff, subclass 42, protocol 01) of any phone, for the plugdev group,
# so the service reaches the phone at boot without a logged-in desktop session.
rule=/etc/udev/rules.d/51-jeeta-adb.rules
want='SUBSYSTEM=="usb", ENV{ID_USB_INTERFACES}=="*:ff4201:*", MODE="0660", GROUP="plugdev"'
if [ "$(cat "$rule" 2>/dev/null)" != "$want" ]; then
  echo "$want" | sudo tee "$rule" >/dev/null
  sudo udevadm control --reload-rules
  sudo udevadm trigger --subsystem-match=usb
fi
if ! id -nG | tr ' ' '\n' | grep -qx plugdev; then
  sudo usermod -aG plugdev "$USER"
  echo "Added $USER to plugdev: it takes effect at the next boot."
fi

# Start user services at boot, without logging in.
sudo loginctl enable-linger "$USER"

mkdir -p "$dest" "$unit_dir"
systemctl --user stop "$unit" 2>/dev/null || true
if [ -f "$here/jeeta-device-bridge" ] && [ "$here" != "$dest" ]; then
  install -m 0755 "$here/jeeta-device-bridge" "$dest/jeeta-device-bridge"
fi
if [ -f "$here/jeeta-device-bridge.toml" ] && [ "$here" != "$dest" ]; then
  install -m 0600 "$here/jeeta-device-bridge.toml" "$dest/jeeta-device-bridge.toml"
fi
[ -f "$dest/jeeta-device-bridge.toml" ] && chmod 0600 "$dest/jeeta-device-bridge.toml"
rm -f "$dest/jeeta-pairing-code.txt"
install -m 0644 "$here/$unit" "$unit_dir/$unit"

systemctl --user daemon-reload
systemctl --user enable --now "$unit"

# A bridge not paired yet writes its pairing code next to its configuration within seconds.
code_file="$dest/jeeta-pairing-code.txt"
for _ in $(seq 1 20); do
  [ -s "$code_file" ] && break
  sleep 1
done
echo
echo "Installed. It starts with the computer and restarts on its own."
if [ -s "$code_file" ]; then
  echo
  echo "  ┌───────────────────────────────────────────────┐"
  printf "  │  Eşleştirme kodu / pairing code:  %-11s │\n" "$(tr -d '\n' < "$code_file")"
  echo "  └───────────────────────────────────────────────┘"
  echo "  Jeeta → Kabiliyetler → Cihazlar → Köprü eşleştir: write this code there (valid 30 minutes)."
  echo "  It is also in $code_file until the bridge is paired."
else
  systemctl --user --no-pager status "$unit" | head -n 5 || true
fi
echo "Log: journalctl --user -u $unit -f"
adb devices -l || true
