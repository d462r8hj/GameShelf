//! GameShelf core.
//!
//! Everything the apps share: the data model, the game library clients (RomM
//! today, more services later), the local library with its save sync rules,
//! and the built-in emulators (NES and Game Boy / Game Boy Color).
//!
//! Like BookShelf's core it has no network stack of its own. Each app passes in
//! an [`HttpTransport`] (URLSession on Apple platforms), so the crate stays pure
//! Rust and builds for every target without native TLS.

uniffi::setup_scaffolding!();

mod client;
mod cores;
mod emu;
mod error;
mod hash;
mod http;
mod model;
#[cfg(feature = "native-http")]
mod native;
mod romm;
mod store;
mod sync;

pub use client::{ServerClient, normalize_server_url, save_file_hash};
pub use cores::*;
pub use emu::{AvInfo, CoreOption, EmulatorKind, EmulatorSession, LibretroCoreInfo, VideoFrame};
pub use emu::{button, native_system_for_file};
pub use error::CoreError;
pub use http::{HttpHeader, HttpRequest, HttpResponse, HttpTransport};
pub use model::*;
#[cfg(feature = "native-http")]
pub use native::NativeTransport;
pub use store::{GameLibrary, ServerStore};
pub use sync::{SaveSyncAction, plan_save_sync};

/// Version of the core, for the apps' About screens.
#[uniffi::export]
pub fn core_version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}
