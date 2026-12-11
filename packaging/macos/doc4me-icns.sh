#!/usr/bin/env bash
# Build the macOS app icon from Doc4Me's original app icon artwork.
#
#   packaging/macos/doc4me-icns.sh OUT.icns
set -euo pipefail
out="$1"
root="$(cd "$(dirname "$0")/../.." && pwd)"
png="$root/assets/app-icon/doc4me-1024.png"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
set="$work/Doc4Me.iconset"
mkdir -p "$set"
for s in 16 32 128 256 512; do
  sips -z "$s" "$s" "$png" --out "$set/icon_${s}x${s}.png" >/dev/null
  d=$((s * 2))
  sips -z "$d" "$d" "$png" --out "$set/icon_${s}x${s}@2x.png" >/dev/null
done
iconutil -c icns "$set" -o "$out"
