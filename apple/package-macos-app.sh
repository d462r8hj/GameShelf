#!/usr/bin/env bash
# Builds dist/GameShelf.app: Rust core + native SwiftUI Mac app, ad-hoc signed
# (like IronNote's package-macos-app.sh).
#
#   apple/package-macos-app.sh            # → dist/GameShelf.app
#   apple/package-macos-app.sh --install  # … and copy it to /Applications
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

# CI sets GAMESHELF_MACOS_ONLY=1; locally keep the iOS slices in the package too.
./build-xcframework.sh ${GAMESHELF_MACOS_ONLY:+--macos-only}
(cd apple && xcodegen generate >/dev/null)
xcodebuild -project apple/GameShelf.xcodeproj -scheme GameShelfMac -configuration Release \
  -derivedDataPath build/DerivedData build | grep -E 'error:|BUILD (SUCCEEDED|FAILED)' || true

APP="$ROOT/build/DerivedData/Build/Products/Release/GameShelf.app"
[[ -d "$APP" ]] || { echo "build failed" >&2; exit 1; }
mkdir -p dist
rm -rf dist/GameShelf.app
cp -R "$APP" dist/
echo "dist/GameShelf.app"

if [[ "${1:-}" == "--install" ]]; then
  rm -rf /Applications/GameShelf.app
  cp -R dist/GameShelf.app /Applications/
  echo "installiert: /Applications/GameShelf.app"
fi
