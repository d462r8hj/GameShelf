//! Prints the cores for a device, one per line: `name<TAB>file<TAB>url`.
//! Used by `apple/import-cores.sh`, so the catalog in `src/cores.rs` stays the single list.
//!
//! cargo run -q -p gameshelf-core --example cores -- ios medium

use gameshelf_core::{
    CoreTarget, PerformanceTier, core_download_url, core_file_name, cores_for_device,
};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let target = match args.get(1).map(String::as_str).unwrap_or("ios") {
        "ios" => CoreTarget::IosArm64,
        "macos" => CoreTarget::MacosArm64,
        "linux" => CoreTarget::LinuxX86_64,
        "linux-arm64" => CoreTarget::LinuxArm64,
        "windows" => CoreTarget::WindowsX86_64,
        "android" => CoreTarget::AndroidArm64,
        other => panic!("unknown target {other}"),
    };
    let tier = match args.get(2).map(String::as_str).unwrap_or("medium") {
        "light" => PerformanceTier::Light,
        "medium" => PerformanceTier::Medium,
        "heavy" => PerformanceTier::Heavy,
        "desktop" => PerformanceTier::Desktop,
        other => panic!("unknown tier {other}"),
    };
    for core in cores_for_device(target, tier) {
        println!(
            "{}\t{}\t{}",
            core.name,
            core_file_name(core.name.clone(), target),
            core_download_url(core.name.clone(), target)
        );
    }
}
