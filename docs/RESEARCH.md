# Research: open-source projects for the iPod touch 7 (December 2026)

Target hardware: iPod touch 7th generation (iPod9,1), Apple A10 Fusion, 2 GB RAM, last system iOS 15.8.
No JIT for sideloaded apps on iOS 15 without a debugger, so only interpreters and software rendering.

## Why not the existing RomM app

[ilyas-hallak/romm-ios-app](https://github.com/ilyas-hallak/romm-ios-app) (MIT) needs iOS 18.6 and uses
`@Observable` (iOS 17) and `NavigationStack` (iOS 16) throughout; it cannot run on the iPod. It was useful as
a reference for RomM's API (save upload fields `saveFile` / `stateFile`, auth) and for its feature set.

## What GameShelf builds on

| Project | License | Used for |
| --- | --- | --- |
| [RetroArch / libretro cores](https://www.libretro.com) | mostly GPL, some non-commercial | the emulators; iOS builds on the buildbot (`apple/ios-arm64`), deployment target iOS 8 |
| [tetanes-core](https://github.com/lukexor/tetanes) | MIT / Apache-2.0 | built-in NES emulator in Rust |
| [mizu-core](https://github.com/Amjad50/mizu) | MIT | built-in Game Boy / Color emulator in Rust |
| [RomM](https://github.com/rommapp/romm) | AGPL-3.0 | the library server (API read from its OpenAPI description) |
| [UniFFI](https://github.com/mozilla/uniffi-rs) | MPL-2.0 | Swift bindings for the Rust core |
| BookShelf (sibling project) | MIT | structure, transport design, SwiftUI look |

## Looked at, not used

- **Delta** ([rileytestut/Delta](https://github.com/rileytestut/Delta)): open source; the current App Store
  version needs iOS 17.4, older source releases targeted iOS 14. Its touch-controller behaviour (sliding between
  buttons) inspired GameShelf's on-screen controls.
- **RetroArch app** itself: runs on iOS 12+, but has no RomM library or save sync.
- **Manic EMU**, **Provenance**, **PPSSPP**: either newer iOS versions or a single system; not needed once the
  libretro cores are in.
- **romm-api** (Rust crate): a RomM client, but with its own HTTP stack; GameShelf keeps BookShelf's injected
  transport so the core needs no TLS library.

## Measurements (Mac, M-series, headless, one core)

Test ROMs: `nestest.nes`, Blargg's `cpu_instrs.gb` (both pass).

| Emulator | Frames per second |
| --- | --- |
| tetanes-core (NES) | ~590 |
| mizu-core (GB) | ~915 |
| gambatte (libretro) | ~5000 |
| fceumm (libretro) | ~4000 |

The A10 is several times slower than the Mac, so the RetroArch cores are the default and the Rust emulators the
fallback. Real frame rates on the iPod are still to be measured (BACKLOG).
