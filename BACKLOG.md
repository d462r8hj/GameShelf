# Backlog

State after milestone 1 (December 2026): the Rust core talks to RomM, plans save sync and runs games (built-in
NES and Game Boy emulators, any software-rendered RetroArch core). The iOS app (iOS 15+, iPod touch 7) browses,
downloads, plays, syncs saves and shows achievements; it is installed on the iPod but not yet tested there
against a real RomM server.

## Next (iOS)

- Test the whole flow on the iPod with a RomM server: download, play, save sync, conflict dialog; measure
  frame rate per core on the A10 and move cores between tiers in `cores.rs` if needed.
- **Unlock achievements while playing:** [rcheevos](https://github.com/RetroAchievements/rcheevos) in
  `gameshelf-libretro` (memory via `retro_get_memory_data` / `SET_MEMORY_MAPS`), login with the user's RA token,
  hardcore mode (no states, no rewind), unlock toasts.
- Core options per core (Settings), controller remapping, turbo / fast-forward, rewind for Light cores.
- Multi-file games (multi-disc, `.cue` + `.bin`, M3U) for Sega CD, PC Engine CD and PlayStation.
- BIOS check per core (`CoreDescriptor.bios`) with a hint which file is missing.
- Metal renderer and shaders (LCD grid, CRT) instead of `CALayer` contents.
- English localisation (String Catalog, like BookShelf).

## Other library services

The model (`ServerKind`, string ids) and `ServerClient` dispatch are prepared; each service is one module in
`gameshelf-core`:

- [Gaseous Server](https://github.com/gaseous-project/gaseous-server) (ROM manager with saves and a web emulator)
- [Retrom](https://github.com/JMBeresford/retrom) (Rust game library server)
- [GameVault](https://github.com/Phalcode/gamevault-backend) (PC games: browse and download only)
- RetroAchievements directly (achievements without RomM), via its web API
- A plain folder / WebDAV / SMB share as a library (`roms/<platform>/`), with saves next to it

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
