Erste Version von GameShelf: deine RomM-Bibliothek zum Spielen, mit Spielstand-Abgleich und Erfolgsanzeige.

**Downloads**
- `linux-x86_64`: Steam Deck, Steam Machine und andere Linux-PCs
- `linux-arm64`: Steam Frame und andere ARM-Linux-Geräte
- `windows-x86_64`: Windows 10 und 11
- `macos-arm64`: Macs mit Apple-Chip (ad-hoc signiert: beim ersten Start Rechtsklick → Öffnen)
- iPhone, iPad und iPod touch (iOS 15+): selbst bauen, siehe `apple/`

**Linux und Steam:** Archiv entpacken, `./install.sh` ausführen. Das installiert GameShelf in `~/.local` und trägt es als Nicht-Steam-Spiel in die Steam-Bibliothek ein (SteamOS: `steamos-add-to-steam`). Im Spielmodus startet GameShelf im Vollbild.

**Emulatoren:** RetroArch-Cores lädt die Desktop-App bei Bedarf vom libretro-Buildbot (Einstellungen → „Alle Cores laden“). NES und Game Boy laufen auch ohne Core.

Noch offen: Erfolge beim Spielen freischalten (rcheevos), Spiele aus mehreren Dateien, Hardware-Rendering für N64, PSP und Dreamcast. Siehe BACKLOG.md.
