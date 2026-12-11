#!/bin/bash
# Builds GameShelf.app for macOS from the desktop app.
#   desktop/macos/bundle.sh                # → dist/GameShelf.app
#   desktop/macos/bundle.sh --install      # also copies it to /Applications
set -euo pipefail
cd "$(dirname "$0")/../.."
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
cargo build -p gameshelf-desktop --release
app=dist/GameShelf.app
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp target/release/gameshelf "$app/Contents/MacOS/GameShelf"

# Icon in the macOS shape (docs/make-icon.swift … mac).
iconset=$(mktemp -d)/GameShelf.iconset
mkdir -p "$iconset"
for s in 16 32 128 256 512; do
  sips -z $s $s docs/icon-macos.png --out "$iconset/icon_${s}x${s}.png" >/dev/null
  sips -z $((s * 2)) $((s * 2)) docs/icon-macos.png --out "$iconset/icon_${s}x${s}@2x.png" >/dev/null
done
iconutil -c icns "$iconset" -o "$app/Contents/Resources/GameShelf.icns"

cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>GameShelf</string>
  <key>CFBundleDisplayName</key><string>GameShelf</string>
  <key>CFBundleIdentifier</key><string>de.raphaelhenkel.GameShelf</string>
  <key>CFBundleExecutable</key><string>GameShelf</string>
  <key>CFBundleIconFile</key><string>GameShelf</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>CFBundleVersion</key><string>$version</string>
  <key>LSMinimumSystemVersion</key><string>11.0</string>
  <key>LSApplicationCategoryType</key><string>public.app-category.games</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSLocalNetworkUsageDescription</key><string>GameShelf verbindet sich mit deinem RomM-Server im lokalen Netz.</string>
</dict>
</plist>
PLIST

# Ad-hoc signature without the hardened runtime, so downloaded cores load.
codesign --force --deep --sign - "$app"
echo "$app ($version)"

if [[ "${1:-}" == "--install" ]]; then
  rm -rf /Applications/GameShelf.app
  cp -R "$app" /Applications/
  echo "installiert: /Applications/GameShelf.app"
fi
