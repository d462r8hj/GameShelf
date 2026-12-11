//! The catalog of RetroArch (libretro) cores GameShelf knows, shared by every app.
//!
//! Each entry says which platforms (RomM / IGDB slugs) a core plays, how much
//! CPU it needs and where the libretro buildbot keeps it for each target. The
//! apps pick the cores that fit their device: the iPod touch 7 (A10, no JIT)
//! takes `Light` and `Medium`; desktops and newer phones take everything.

use serde::{Deserialize, Serialize};

/// How much a core asks of the device. Measured against the A10 (iPod touch 7,
/// iPhone 7) without JIT, the weakest device GameShelf targets.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, uniffi::Enum,
)]
#[serde(rename_all = "camelCase")]
pub enum PerformanceTier {
    /// 8-bit and handheld systems: full speed with room to spare on an A10.
    Light,
    /// 16-bit and GBA: full speed on an A10.
    Medium,
    /// 32-bit systems: playable on an A10 for many games, but not all.
    Heavy,
    /// Needs a JIT or a GPU renderer: desktops and recent phones only.
    Desktop,
}

/// Where a build of the cores comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, uniffi::Enum)]
#[serde(rename_all = "camelCase")]
pub enum CoreTarget {
    IosArm64,
    MacosArm64,
    LinuxX86_64,
    LinuxArm64,
    WindowsX86_64,
    AndroidArm64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, uniffi::Record)]
#[serde(rename_all = "camelCase")]
pub struct CoreDescriptor {
    /// libretro name, as in `<name>_libretro.so`. Also the emulator tag for saves.
    pub name: String,
    pub display_name: String,
    /// Platform slugs (RomM / IGDB) this core plays.
    pub platforms: Vec<String>,
    pub tier: PerformanceTier,
    /// BIOS files the core needs in the system folder (empty: none).
    pub bios: Vec<String>,
    /// The core's license forbids commercial use.
    pub non_commercial: bool,
    /// Does not work on iOS (needs a JIT or OpenGL).
    pub ios_unsupported: bool,
}

const NES: &[&str] = &["nes", "famicom", "fds"];
const GB: &[&str] = &["gb", "gbc"];
const SNES: &[&str] = &["snes", "sfam"];
const MEGADRIVE: &[&str] = &[
    "genesis-slash-megadrive",
    "genesis",
    "megadrive",
    "sms",
    "gamegear",
    "sg1000",
    "segacd",
    "sega-cd",
];
const PCE: &[&str] = &[
    "tg16",
    "turbografx16--1",
    "turbografx-16-slash-pc-engine",
    "pc-engine",
    "pce",
    "pcengine",
    "pc-engine-cd",
    "pce-cd",
    "pcecd",
    "turbografx-cd",
    "turbografx-16-slash-pc-engine-cd",
    "supergrafx",
];

struct Entry {
    name: &'static str,
    display: &'static str,
    platforms: &'static [&'static str],
    tier: PerformanceTier,
    bios: &'static [&'static str],
    non_commercial: bool,
    ios_unsupported: bool,
}

const fn entry(
    name: &'static str,
    display: &'static str,
    platforms: &'static [&'static str],
    tier: PerformanceTier,
) -> Entry {
    Entry {
        name,
        display,
        platforms,
        tier,
        bios: &[],
        non_commercial: false,
        ios_unsupported: false,
    }
}

use PerformanceTier::*;

/// Ordered by preference: for a platform, the first core that is installed wins.
const CATALOG: &[Entry] = &[
    entry("fceumm", "FCEUmm", NES, Light),
    entry("nestopia", "Nestopia UE", NES, Light),
    entry("gambatte", "Gambatte", GB, Light),
    entry("sameboy", "SameBoy", GB, Light),
    entry("mgba", "mGBA", &["gba", "gb", "gbc"], Medium),
    Entry {
        non_commercial: true,
        ..entry("snes9x2010", "Snes9x 2010", SNES, Medium)
    },
    Entry {
        non_commercial: true,
        ..entry("genesis_plus_gx", "Genesis Plus GX", MEGADRIVE, Light)
    },
    entry(
        "picodrive",
        "PicoDrive",
        &[
            "sega32",
            "sega-32x",
            "genesis-slash-megadrive",
            "segacd",
            "sms",
        ],
        Medium,
    ),
    entry("mednafen_pce_fast", "Beetle PCE FAST", PCE, Light),
    entry(
        "mednafen_ngp",
        "Beetle NeoPop",
        &["neo-geo-pocket", "neo-geo-pocket-color", "ngp", "ngpc"],
        Light,
    ),
    entry(
        "mednafen_wswan",
        "Beetle Cygne",
        &["wonderswan", "wonderswan-color", "ws", "wsc"],
        Light,
    ),
    entry("handy", "Handy", &["lynx", "atari-lynx"], Light),
    entry(
        "stella2014",
        "Stella 2014",
        &["atari2600", "atari-2600"],
        Light,
    ),
    entry(
        "prosystem",
        "ProSystem",
        &["atari7800", "atari-7800"],
        Light,
    ),
    entry("pokemini", "PokeMini", &["pokemon-mini"], Light),
    Entry {
        non_commercial: true,
        ..entry(
            "fbneo",
            "FinalBurn Neo",
            &["arcade", "neogeoaes", "neogeomvs", "neogeo", "cps1", "cps2"],
            Medium,
        )
    },
    Entry {
        bios: &["scph5501.bin"],
        ..entry(
            "pcsx_rearmed",
            "PCSX ReARMed",
            &["ps", "psx", "playstation"],
            Heavy,
        )
    },
    entry("melonds", "melonDS", &["nds"], Heavy),
    Entry {
        ios_unsupported: true,
        ..entry("mupen64plus_next", "Mupen64Plus-Next", &["n64"], Desktop)
    },
    Entry {
        ios_unsupported: true,
        ..entry("ppsspp", "PPSSPP", &["psp"], Desktop)
    },
    Entry {
        ios_unsupported: true,
        ..entry("flycast", "Flycast", &["dc", "dreamcast"], Desktop)
    },
];

/// Every core GameShelf knows, most preferred first.
#[uniffi::export]
pub fn core_catalog() -> Vec<CoreDescriptor> {
    CATALOG
        .iter()
        .map(|e| CoreDescriptor {
            name: e.name.into(),
            display_name: e.display.into(),
            platforms: e.platforms.iter().map(|s| s.to_string()).collect(),
            tier: e.tier,
            bios: e.bios.iter().map(|s| s.to_string()).collect(),
            non_commercial: e.non_commercial,
            ios_unsupported: e.ios_unsupported,
        })
        .collect()
}

/// The cores that fit a device: up to `max_tier`, and none that cannot run on the target.
#[uniffi::export]
pub fn cores_for_device(target: CoreTarget, max_tier: PerformanceTier) -> Vec<CoreDescriptor> {
    core_catalog()
        .into_iter()
        .filter(|c| c.tier <= max_tier)
        .filter(|c| !(target == CoreTarget::IosArm64 && c.ios_unsupported))
        .collect()
}

/// Cores in the catalog that play a platform, most preferred first.
#[uniffi::export]
pub fn cores_for_platform(slug: String) -> Vec<CoreDescriptor> {
    let slug = slug.to_ascii_lowercase();
    core_catalog()
        .into_iter()
        .filter(|c| c.platforms.contains(&slug))
        .collect()
}

impl CoreTarget {
    /// The target this program was built for, if the buildbot has cores for it.
    pub fn current() -> Option<CoreTarget> {
        if cfg!(target_os = "ios") {
            Some(CoreTarget::IosArm64)
        } else if cfg!(target_os = "android") {
            Some(CoreTarget::AndroidArm64)
        } else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
            Some(CoreTarget::MacosArm64)
        } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
            Some(CoreTarget::LinuxX86_64)
        } else if cfg!(all(target_os = "linux", target_arch = "aarch64")) {
            Some(CoreTarget::LinuxArm64)
        } else if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
            Some(CoreTarget::WindowsX86_64)
        } else {
            None
        }
    }
}

/// The core's address on the libretro buildbot (nightly), as a zip.
#[uniffi::export]
pub fn core_download_url(name: String, target: CoreTarget) -> String {
    let base = "https://buildbot.libretro.com/nightly";
    let file = core_file_name(name, target);
    let dir = match target {
        CoreTarget::IosArm64 => "apple/ios-arm64",
        CoreTarget::MacosArm64 => "apple/osx/arm64",
        CoreTarget::LinuxX86_64 => "linux/x86_64",
        CoreTarget::LinuxArm64 => "linux/aarch64",
        CoreTarget::WindowsX86_64 => "windows/x86_64",
        CoreTarget::AndroidArm64 => "android/latest/arm64-v8a",
    };
    if target == CoreTarget::AndroidArm64 {
        format!("{base}/{dir}/{file}.zip")
    } else {
        format!("{base}/{dir}/latest/{file}.zip")
    }
}

/// The library's file name inside the zip.
#[uniffi::export]
pub fn core_file_name(name: String, target: CoreTarget) -> String {
    match target {
        // Most iOS builds carry an `_ios` suffix; a few newer ones do not.
        CoreTarget::IosArm64 if IOS_WITHOUT_SUFFIX.contains(&name.as_str()) => {
            format!("{name}_libretro.dylib")
        }
        CoreTarget::IosArm64 => format!("{name}_libretro_ios.dylib"),
        CoreTarget::MacosArm64 => format!("{name}_libretro.dylib"),
        CoreTarget::LinuxX86_64 | CoreTarget::LinuxArm64 => format!("{name}_libretro.so"),
        CoreTarget::WindowsX86_64 => format!("{name}_libretro.dll"),
        CoreTarget::AndroidArm64 => format!("{name}_libretro_android.so"),
    }
}

const IOS_WITHOUT_SUFFIX: &[&str] = &["mgba", "flycast", "ppsspp", "swanstation", "melondsds"];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ipod_gets_no_heavy_or_desktop_cores() {
        let cores = cores_for_device(CoreTarget::IosArm64, PerformanceTier::Medium);
        assert!(cores.iter().any(|c| c.name == "snes9x2010"));
        assert!(cores.iter().all(|c| c.tier <= PerformanceTier::Medium));
        let all = cores_for_device(CoreTarget::IosArm64, PerformanceTier::Desktop);
        assert!(!all.iter().any(|c| c.name == "mupen64plus_next"));
        assert!(all.iter().any(|c| c.name == "pcsx_rearmed"));
    }

    #[test]
    fn platform_lookup_and_urls() {
        let gba: Vec<_> = cores_for_platform("GBA".into())
            .into_iter()
            .map(|c| c.name)
            .collect();
        assert_eq!(gba, vec!["mgba"]);
        assert_eq!(
            core_download_url("gambatte".into(), CoreTarget::IosArm64),
            "https://buildbot.libretro.com/nightly/apple/ios-arm64/latest/gambatte_libretro_ios.dylib.zip"
        );
        assert_eq!(
            core_file_name("mgba".into(), CoreTarget::IosArm64),
            "mgba_libretro.dylib"
        );
        assert_eq!(
            core_download_url("mgba".into(), CoreTarget::LinuxX86_64),
            "https://buildbot.libretro.com/nightly/linux/x86_64/latest/mgba_libretro.so.zip"
        );
        assert_eq!(
            core_download_url("mgba".into(), CoreTarget::LinuxArm64),
            "https://buildbot.libretro.com/nightly/linux/aarch64/latest/mgba_libretro.so.zip"
        );
    }
}
