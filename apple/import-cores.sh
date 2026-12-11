#!/usr/bin/env bash
# Imports RetroArch (libretro) cores into the iOS app.
#
# iOS only runs code signed together with the app, so cores are imported at
# build time: this script downloads them from the libretro buildbot (or takes
# a local .dylib), wraps each one as a framework in apple/Cores/Frameworks and
# writes apple/Cores/cores.json. Xcode copies and signs them into the app.
#
# Usage:
#   ./import-cores.sh                  # every core the iPod touch 7 plays well (tier "medium")
#   ./import-cores.sh --tier heavy     # also PlayStation and Nintendo DS (slower on an A10)
#   ./import-cores.sh nestopia sameboy # only these (names from gameshelf-core/src/cores.rs)
#   ./import-cores.sh ~/x_libretro_ios.dylib   # a core you built yourself
#   ./import-cores.sh --list           # show what would be imported
#   ./import-cores.sh --clean          # remove all imported cores
#
# The list of cores, their tiers and download addresses come from the Rust
# catalog (gameshelf-core/src/cores.rs). Cores keep their own licenses; some
# (Snes9x, Genesis Plus GX, FinalBurn Neo) forbid commercial use.
set -euo pipefail

APPLE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(dirname "$APPLE")"
CORES="$APPLE/Cores"
FRAMEWORKS="$CORES/Frameworks"
CACHE="$CORES/.cache"
export PATH="$HOME/.cargo/bin:$PATH"

TIER=medium
LIST=0
NAMES=()
FILES=()
while [[ $# -gt 0 ]]; do
  case "$1" in
    --tier) TIER="$2"; shift 2 ;;
    --list) LIST=1; shift ;;
    --clean) rm -rf "$FRAMEWORKS" "$CORES/cores.json"; echo "removed all cores"; exit 0 ;;
    -h|--help) sed -n '2,22p' "$0"; exit 0 ;;
    *.dylib) FILES+=("$1"); shift ;;
    *) NAMES+=("$1"); shift ;;
  esac
done

CATALOG="$(cd "$ROOT" && cargo run -q -p gameshelf-core --example cores -- ios desktop)"
SELECTED="$(cd "$ROOT" && cargo run -q -p gameshelf-core --example cores -- ios "$TIER")"
if [[ ${#NAMES[@]} -gt 0 ]]; then
  SELECTED=""
  for name in "${NAMES[@]}"; do
    line="$(printf '%s\n' "$CATALOG" | awk -F'\t' -v n="$name" '$1 == n')"
    [[ -n "$line" ]] || { echo "unknown core: $name (see gameshelf-core/src/cores.rs)" >&2; exit 2; }
    SELECTED+="$line"$'\n'
  done
fi
if [[ ${#FILES[@]} -gt 0 && ${#NAMES[@]} -eq 0 ]]; then SELECTED=""; fi

if [[ $LIST -eq 1 ]]; then
  printf '%s\n' "$SELECTED" | awk -F'\t' 'NF { print $1 "\t" $3 }'
  exit 0
fi

mkdir -p "$FRAMEWORKS" "$CACHE"

# Wraps a dylib as <name>_libretro.framework (iOS only embeds frameworks).
wrap() {
  local name="$1" dylib="$2"
  local fw="$FRAMEWORKS/${name}_libretro.framework"
  local bin="$fw/${name}_libretro"
  rm -rf "$fw"
  mkdir -p "$fw"
  cp "$dylib" "$bin"
  chmod 755 "$bin"
  install_name_tool -id "@rpath/${name}_libretro.framework/${name}_libretro" "$bin" 2>/dev/null
  # The buildbot signature would not survive the copy into the app: Xcode signs it again.
  codesign --remove-signature "$bin" 2>/dev/null || true
  local bundle_id
  bundle_id="de.raphaelhenkel.gameshelf.core.$(printf '%s' "$name" | tr '_' '-')"
  cat > "$fw/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleExecutable</key><string>${name}_libretro</string>
  <key>CFBundleIdentifier</key><string>${bundle_id}</string>
  <key>CFBundleName</key><string>${name}</string>
  <key>CFBundlePackageType</key><string>FMWK</string>
  <key>CFBundleShortVersionString</key><string>1.0</string>
  <key>CFBundleVersion</key><string>1</string>
  <key>CFBundleSupportedPlatforms</key><array><string>iPhoneOS</string></array>
  <key>MinimumOSVersion</key><string>15.0</string>
</dict>
</plist>
PLIST
  echo "  ✓ $name ($(du -sh "$bin" | cut -f1))"
}

echo "==> Importing cores (tier: $TIER)"
while IFS=$'\t' read -r name file url; do
  [[ -n "${name:-}" ]] || continue
  zip="$CACHE/$file.zip"
  if [[ ! -s "$zip" ]] || [[ -n "$(find "$zip" -mtime +7 2>/dev/null)" ]]; then
    curl -fsSL --retry 3 -o "$zip.part" "$url" || { echo "  ✗ $name: download failed ($url)" >&2; rm -f "$zip.part"; continue; }
    mv "$zip.part" "$zip"
  fi
  work="$CACHE/$name"
  rm -rf "$work"; mkdir -p "$work"
  unzip -oq "$zip" -d "$work"
  dylib="$(find "$work" -name '*.dylib' | head -1)"
  [[ -n "$dylib" ]] || { echo "  ✗ $name: no dylib in $zip" >&2; continue; }
  wrap "$name" "$dylib"
done <<< "$SELECTED"

for path in "${FILES[@]+"${FILES[@]}"}"; do
  base="$(basename "$path")"
  name="${base%%_libretro*}"
  wrap "$name" "$path"
done

# Manifest of what is installed; the app matches it with the Rust catalog.
{
  echo "["
  first=1
  for fw in "$FRAMEWORKS"/*_libretro.framework; do
    [[ -d "$fw" ]] || continue
    name="$(basename "$fw" _libretro.framework)"
    [[ $first -eq 1 ]] || echo ","
    first=0
    printf '  {"name": "%s", "framework": "%s"}' "$name" "$(basename "$fw")"
  done
  echo ""
  echo "]"
} > "$CORES/cores.json"
echo "==> $(grep -c '"name"' "$CORES/cores.json") cores in $CORES/cores.json"
