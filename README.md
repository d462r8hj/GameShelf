<img src="docs/icon.png" width="96" align="right" alt="GameShelf icon">

# GameShelf

**Your RomM game library on iPhone, iPad and the iPod touch, in the style of BookShelf.** Games load on
demand, battery saves and save states sync with the server (like Audiobookshelf syncs listening progress),
achievements from RetroAchievements show up per game, and a Bluetooth controller works in the menus and in
the games.

| Platform | Where | Status |
| --- | --- | --- |
| iPhone, iPad, iPod touch (iOS 15+) | [`apple/`](apple/) | first version: SwiftUI, Liquid Glass on iOS 26 |
| Rust core: model, RomM client, library and save sync rules, core catalog, emulation | [`gameshelf-core/`](gameshelf-core/) | done, `cargo test` |
| libretro frontend (runs RetroArch cores), platform-neutral | [`gameshelf-libretro/`](gameshelf-libretro/) | done |
| macOS 14+ | [`apple/GameShelfMac/`](apple/GameShelfMac/) | native SwiftUI app (sidebar, grid, details, Settings window), shares the iOS app's services; cores downloaded at run time |
| Linux x86_64 (Steam Deck, Steam Machine), Linux arm64 (Steam Frame), Windows | [`desktop/`](desktop/) | big-screen app for the controller and Steam's game mode (egui); native GTK 4 and WinUI 3 apps planned |
| Android | – | planned, on the same core (see [BACKLOG.md](BACKLOG.md)) |

Languages: German (English to follow).

## Features

- **Servers:** several RomM servers (4.x and 5.x), password or API token. More library services are planned:
  the model and `ServerClient` are built for it.
- **Jetzt spielen, Bibliothek, Plattformen, Suche** like BookShelf's tabs: last game, recently played,
  shelves per server (Recently Added, Favourites, With Achievements), all platforms, search across servers.
- **Playing:**
  - **RetroArch cores** (libretro), imported at build time from the libretro buildbot. For the iPod touch 7
    (A10, no JIT) the default set covers NES, Famicom Disk System, Game Boy / Color, Game Boy Advance,
    SNES, Mega Drive / Genesis, Master System, Game Gear, Sega CD, 32X, PC Engine / TurboGrafx, Neo Geo
    Pocket, WonderSwan, Lynx, Atari 2600 / 7800, Pokémon mini and arcade (FinalBurn Neo).
  - **Built-in emulators in Rust:** NES ([tetanes-core](https://github.com/lukexor/tetanes)) and Game Boy /
    Color ([mizu-core](https://github.com/Amjad50/mizu)), as a fallback without any core.
  - The emulator per platform can be chosen in Settings and per game.
- **Saves:** battery saves in RetroArch's `.srm` format are pulled before a game starts and pushed after it
  ends; when both sides changed, the app asks which one counts and keeps the other on the server. Save states
  (quick save in the pause menu) are uploaded too.
- **Achievements:** list per game with badges, earned / hardcore state and points, totals on the home screen
  (from RomM's RetroAchievements integration).
- **Controller:** Xbox, PlayStation, 8BitDo and MFi controllers. Menus: D-pad moves the focus, A selects,
  B goes back, L/R switch tabs, Menu opens Settings. In games: RetroArch layout; Home or Select + Start
  opens the pause menu. Without a controller: on-screen controls (portrait and landscape).
- **Files app:** saves, states and the `system` folder (BIOS files) are visible in the Files app.

## Architecture

Same idea as BookShelf: the Rust core has no network stack of its own; the app passes in an `HttpTransport`
(URLSession on Apple), so the core is pure Rust. Bindings come from [UniFFI](https://mozilla.github.io/uniffi-rs/).

- `gameshelf-core`: model, RomM client (`romm.rs`), `ServerClient` dispatch for further services, the local
  library and server list (`store.rs`), save sync rules (`sync.rs`), the core catalog with performance tiers and
  buildbot addresses for every platform (`cores.rs`), and `EmulatorSession` (`emu/`), which runs a built-in
  emulator or a RetroArch core on its own thread and hands out video (RGBA) and audio (stereo float) per frame.
- `gameshelf-libretro`: a minimal libretro frontend (dlopen, callbacks, software rendering, `.srm`, save states).
  It is the only crate with `unsafe` and works the same on iOS, macOS, Linux, Windows and Android.

iOS runs only code signed with the app, so cores are not downloaded inside the app: `apple/import-cores.sh`
fetches them from the buildbot and wraps each as a framework, and an Xcode build phase signs and embeds them.

## Build

### Core

```bash
cargo test -p gameshelf-core
# run a game headless (NES / Game Boy built in, or any libretro core for the Mac):
cargo run --release -p gameshelf-core --example play -- nes game.nes 600 frame.ppm
cargo run --release -p gameshelf-core --example play -- path/to/gambatte_libretro.dylib game.gb 600 frame.ppm
```

### Apple

Requirements: Xcode 26 or later, Rust with `aarch64-apple-ios` and `aarch64-apple-ios-sim`,
[XcodeGen](https://github.com/yonaskolb/XcodeGen).

```bash
./build-xcframework.sh          # Rust core → generated/GameShelfCorePackage
apple/import-cores.sh           # RetroArch cores for the iPod touch class (see --help)
cd apple && xcodegen generate && open GameShelf.xcodeproj
```

`apple/import-cores.sh --tier heavy` adds PlayStation (PCSX ReARMed) and Nintendo DS (melonDS), which run on an
A10 but not at full speed in every game. `apple/import-cores.sh nestopia ~/my_core_libretro_ios.dylib` imports
single cores. N64, PSP and Dreamcast need a JIT or OpenGL and are left out on iOS.

On iOS 15 devices Xcode 26+ cannot run the app from Xcode; install the built app with
`ideviceinstaller install build/…/GameShelf.app` (libimobiledevice) instead.

For simulator tests, `-addServer "Name|http://host:8080|user|password"` sets up a server at launch (Debug only).

### Desktop (Linux, Windows, macOS)

```bash
cargo run --release -p gameshelf-desktop          # window; --fullscreen for the TV look
apple/package-macos-app.sh --install              # native Mac app (SwiftUI) → /Applications
```

On Linux: `sudo apt install libasound2-dev libudev-dev` (Ubuntu) to build. The release archives carry
`install.sh`, which installs into `~/.local` and adds GameShelf to the Steam library (`steamos-add-to-steam` on
SteamOS). Inside Steam's game mode it starts in full screen. The desktop app downloads RetroArch cores from the
buildbot when a game needs them, up to the `Heavy` tier (no hardware rendering yet).

Releases: pushing a tag `vX.Y.Z` builds Linux x86_64 / arm64, Windows and macOS and publishes them
(`.github/workflows/release.yml`).

## License

MIT, see [LICENSE](LICENSE). The RetroArch cores are not part of the repository; each keeps its own license
(GPL for most, non-commercial for Snes9x, Genesis Plus GX and FinalBurn Neo). tetanes-core is MIT/Apache-2.0,
mizu-core MIT.
