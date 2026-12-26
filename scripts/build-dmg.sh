#!/usr/bin/env bash
set -euo pipefail

# Build a styled macOS drag-to-install DMG with HiDPI Retina background,
# exact Finder icon placement, hidden toolbar/sidebar, and custom volume icon.
#
# Usage:
#   scripts/build-dmg.sh <path-to-PawCursor.app> <output.dmg> [volume-name]

if [ "$#" -lt 2 ] || [ "$#" -gt 3 ]; then
  echo "Usage: $0 <path-to-PawCursor.app> <output.dmg> [volume-name]" >&2
  exit 1
fi

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
APP_SRC="$1"
OUT_DMG="$2"
VOL_NAME="${3:-PawCursor}"

BG_TIFF="$ROOT/assets/dmg/background.tiff"
ICON_ICNS="$ROOT/assets/icon/AppIcon.icns"
APP_NAME="$(basename "$APP_SRC")"

if [ ! -d "$APP_SRC" ]; then
  echo "ERROR: App bundle not found: $APP_SRC" >&2
  exit 1
fi

if [ ! -f "$BG_TIFF" ]; then
  echo "ERROR: DMG background not found: $BG_TIFF (run: node scripts/generate-dmg-bg.mjs)" >&2
  exit 1
fi

mkdir -p "$(dirname "$OUT_DMG")"

WORK_DIR="$(mktemp -d)"
STAGE="$WORK_DIR/stage"
RW_DMG="$WORK_DIR/rw.dmg"
MOUNT_DIR=""
DEVICE=""

cleanup() {
  if [ -n "$DEVICE" ]; then
    hdiutil detach "$DEVICE" -quiet 2>/dev/null || hdiutil detach "$DEVICE" -force -quiet 2>/dev/null || true
  fi
  rm -rf "$WORK_DIR"
}
trap cleanup EXIT

mkdir -p "$STAGE/.background"
cp -R "$APP_SRC" "$STAGE/$APP_NAME"
ln -s /Applications "$STAGE/Applications"
cp -f "$BG_TIFF" "$STAGE/.background/background.tiff"

if [ -f "$ICON_ICNS" ]; then
  cp -f "$ICON_ICNS" "$STAGE/.VolumeIcon.icns"
fi

# Calculate RW image size with generous headroom for .DS_Store and HFS+ metadata.
STAGE_MB="$(du -sm "$STAGE" | awk '{print $1}')"
DMG_MB="$((STAGE_MB + 36))"

hdiutil create \
  -volname "$VOL_NAME" \
  -srcfolder "$STAGE" \
  -fs HFS+ \
  -fsargs "-c c=64,a=16,e=16" \
  -format UDRW \
  -size "${DMG_MB}m" \
  "$RW_DMG" >/dev/null

ATTACH_OUT="$(hdiutil attach -readwrite -noverify -noautoopen "$RW_DMG")"
DEVICE="$(echo "$ATTACH_OUT" | awk 'NR==1 {print $1}')"
MOUNT_DIR="$(echo "$ATTACH_OUT" | awk -F'\t' '/\/Volumes\// {print $NF; exit}')"

if [ -z "$DEVICE" ] || [ -z "$MOUNT_DIR" ]; then
  echo "ERROR: Failed to attach temporary DMG" >&2
  echo "$ATTACH_OUT" >&2
  exit 1
fi

# Write deterministic Finder layout (.DS_Store) directly using Python stdlib + native NSURL bookmark.
# Works reliably regardless of `DSDontWriteUSBStores` and in headless CI runners.
python3 "$ROOT/scripts/write-dsstore.py" "$MOUNT_DIR" "$APP_NAME" "$VOL_NAME"

# Hide background folder and enable custom volume icon.
chflags hidden "$MOUNT_DIR/.background" 2>/dev/null || true
if [ -f "$MOUNT_DIR/.VolumeIcon.icns" ] && command -v SetFile >/dev/null 2>&1; then
  SetFile -c icnC "$MOUNT_DIR/.VolumeIcon.icns" 2>/dev/null || true
  SetFile -a C "$MOUNT_DIR" 2>/dev/null || true
fi

# Clean transient Finder/FS metadata and flush to disk.
rm -rf "$MOUNT_DIR/.fseventsd" "$MOUNT_DIR/.Trashes" 2>/dev/null || true
sync
sleep 1

# Detach with retries (Finder occasionally holds a brief lock right after closing).
for _ in 1 2 3 4 5; do
  if hdiutil detach "$DEVICE" -quiet 2>/dev/null; then
    DEVICE=""
    break
  fi
  sleep 1
done
if [ -n "$DEVICE" ]; then
  hdiutil detach "$DEVICE" -force -quiet
  DEVICE=""
fi

rm -f "$OUT_DMG"
hdiutil convert "$RW_DMG" -format UDZO -imagekey zlib-level=9 -o "$OUT_DMG" >/dev/null
echo "created styled DMG: $OUT_DMG"
