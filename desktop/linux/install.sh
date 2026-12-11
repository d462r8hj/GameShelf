#!/bin/bash
# Installs GameShelf for the current user (no root, works on SteamOS's
# read-only system) and adds it to the Steam library.
#   ./install.sh            install and add to Steam
#   ./install.sh --no-steam install only
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
prefix="$HOME/.local"
mkdir -p "$prefix/bin" "$prefix/share/applications" "$prefix/share/icons/hicolor/512x512/apps"
install -m 755 "$here/gameshelf" "$prefix/bin/gameshelf"
install -m 644 "$here/de.raphaelhenkel.GameShelf.png" "$prefix/share/icons/hicolor/512x512/apps/"
desktop="$prefix/share/applications/de.raphaelhenkel.GameShelf.desktop"
sed "s|^Exec=.*|Exec=$prefix/bin/gameshelf|" "$here/de.raphaelhenkel.GameShelf.desktop" > "$desktop"
update-desktop-database "$prefix/share/applications" 2>/dev/null || true
echo "GameShelf installiert: $prefix/bin/gameshelf"

[[ "${1:-}" == "--no-steam" ]] && exit 0
if command -v steamos-add-to-steam >/dev/null; then
  # SteamOS: adds a non-Steam shortcut through the running Steam client.
  steamos-add-to-steam "$desktop" && echo "In die Steam-Bibliothek eingetragen."
elif command -v steam >/dev/null; then
  steam "steam://addnonsteamgame/$(python3 -c 'import sys,urllib.parse;print(urllib.parse.quote(sys.argv[1]))' "$prefix/bin/gameshelf")" >/dev/null 2>&1 &
  echo "Steam fragt nach, ob GameShelf als Nicht-Steam-Spiel hinzugefügt werden soll."
else
  echo "Steam nicht gefunden: GameShelf in Steam über „Ein Nicht-Steam-Spiel hinzufügen“ eintragen."
fi
echo "Tipp: In Steam unter Eigenschaften → Controller das Layout „Gamepad“ wählen."
