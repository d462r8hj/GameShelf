# Backlog

State after milestone 1 (December 2026): the Rust core talks to RomM, plans save sync and runs games (built-in
NES and Game Boy emulators, any software-rendered RetroArch core). The iOS app (iOS 15+, iPod touch 7) browses,
downloads, plays, syncs saves and shows achievements; it is installed on the iPod but not yet tested there
against a real RomM server.

## Next (iOS)

- Test the whole flow on the iPod with a RomM server: download, play, save sync, conflict dialog; measure
  frame rate per core on the A10 and move cores between tiers in `cores.rs` if needed.
- Core options per core (Settings), controller remapping, turbo / fast-forward, rewind for Light cores.
- Multi-file games (multi-disc, `.cue` + `.bin`, M3U) for Sega CD, PC Engine CD and PlayStation.
- BIOS check per core (`CoreDescriptor.bios`) with a hint which file is missing.
- Metal renderer and shaders (LCD grid, CRT) instead of `CALayer` contents.
- English localisation (String Catalog, like BookShelf).

## Achievements (RetroAchievements)

Today GameShelf only shows achievements that RomM reports (list, badges, earned / hardcore, totals). Unlocking
them while playing needs its own work, the same on every platform because it lives in the Rust core:

- [rcheevos](https://github.com/RetroAchievements/rcheevos) (MIT, C) built into `gameshelf-libretro` with `cc`;
  game memory via `retro_get_memory_data` / `RETRO_ENVIRONMENT_SET_MEMORY_MAPS`, checked once per frame.
- Game identification with rcheevos' hash per console (`rc_hash`), compared with RomM's `ra_id`.
- Login with RetroAchievements user name and token (stored like the server secret), session start, unlocks
  and leaderboard entries sent to retroachievements.org through the app's `HttpTransport`; queued and retried
  when offline (iPod on the road).
- Hardcore mode: no save states, rewind, cheats or slow motion; softcore otherwise. Setting per game.
- Unlock toasts with badge and points in the player (iOS, desktop), rich presence text.
- Progress back to RomM: refresh `ra_progression` after a session, so shelves and totals stay current.
- Optional: achievements for the built-in emulators (tetanes, mizu) by exposing their memory the same way.

## Other library services

The model (`ServerKind`, string ids) and `ServerClient` dispatch are prepared; each service is one module in
`gameshelf-core`:

- [Gaseous Server](https://github.com/gaseous-project/gaseous-server) (ROM manager with saves and a web emulator)
- [Retrom](https://github.com/JMBeresford/retrom) (Rust game library server)
- [GameVault](https://github.com/Phalcode/gamevault-backend) (PC games: browse and download only)
- RetroAchievements directly (achievements without RomM), via its web API
- A plain folder / WebDAV / SMB share as a library (`roms/<platform>/`), with saves next to it

## Desktop app (`desktop/`)

- Native GUI first, like IronNote: macOS is done (SwiftUI, `apple/GameShelfMac`). Next: GTK 4 / libadwaita on
  Linux and WinUI 3 on Windows (C ABI with JSON requests like `ironnote-ffi`), following GiroCrab/DESIGN.md.
  The egui app stays as the Steam game-mode / controller front end.
- Mac: controller navigation in the sidebar and grid (the iOS NavLayer), a player window of its own.
- Secrets in the system keyring instead of `secrets.json` (mode 600).
- Flatpak for Linux, MSI for Windows, notarised DMG for macOS.
- Steam artwork (grid, hero, logo) for the library entry; Steam Input default layout.
- Test on the Steam Frame (arm64): buildbot `linux/aarch64` cores, performance.

## Other platforms

Like BookShelf, every platform gets a native UI on the same core:

- **macOS** (SwiftUI, Mac Catalyst or native): cores from `apple/osx/arm64`, all tiers.
- **Android** (Jetpack Compose): `build-android.sh` like BookShelf, cores from the buildbot's Android folder,
  `CoreTarget::AndroidArm64`.
- **Linux** (GTK 4 / libadwaita) and **Windows** (WinUI 3): a `gameshelf-desktop` crate with a ureq transport
  and a JSON-over-C interface, like `bookshelf-desktop`; cores loaded at run time (no signing restriction), so
  these apps can download cores themselves with `core_download_url`.
- On desktops the `Desktop` tier (N64, PSP, Dreamcast) needs hardware rendering: add
  `RETRO_ENVIRONMENT_SET_HW_RENDER` (OpenGL / Vulkan) to `gameshelf-libretro`.

## Core

- Async API (UniFFI async) instead of blocking calls.
- Save sync through RomM 5's device sync API (slots, device ids) once it is stable.
- Resampling to the device rate in Rust (today AVAudioEngine converts).
