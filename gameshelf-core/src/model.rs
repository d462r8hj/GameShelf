//! The data model shared by every app. Ids are strings so that other services
//! (with UUIDs or slugs) fit in later without changing the apps.

use serde::{Deserialize, Serialize};

/// The kind of game library service. RomM is the first; the others are
/// planned (see BACKLOG.md) and share this model.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, uniffi::Enum)]
#[serde(rename_all = "camelCase")]
pub enum ServerKind {
    Romm,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, uniffi::Record)]
#[serde(rename_all = "camelCase")]
pub struct ServerConfig {
    pub id: String,
    pub kind: ServerKind,
    pub name: String,
    pub url: String,
    /// Empty when the secret is an API token rather than a password.
    pub user: String,
}

impl ServerConfig {
    pub fn display_name(&self) -> String {
        if self.name.trim().is_empty() {
            url::Url::parse(&self.url)
                .ok()
                .and_then(|u| u.host_str().map(str::to_string))
                .unwrap_or_else(|| self.url.clone())
        } else {
            self.name.clone()
        }
    }
}

/// Server name for lists: the name, or the host when there is none.
#[uniffi::export]
pub fn server_display_name(server: ServerConfig) -> String {
    server.display_name()
}

/// Systems with a built-in emulator.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, uniffi::Enum)]
#[serde(rename_all = "camelCase")]
pub enum System {
    Nes,
    GameBoy,
    GameBoyColor,
}

impl System {
    /// Maps a RomM / IGDB platform slug.
    pub fn from_slug(slug: &str) -> Option<System> {
        match slug.to_ascii_lowercase().as_str() {
            "nes" | "famicom" | "fds" => Some(System::Nes),
            "gb" | "gameboy" => Some(System::GameBoy),
            "gbc" | "gameboy-color" => Some(System::GameBoyColor),
            _ => None,
        }
    }

    pub fn from_extension(ext: &str) -> Option<System> {
        match ext.to_ascii_lowercase().trim_start_matches('.') {
            "nes" => Some(System::Nes),
            "gb" => Some(System::GameBoy),
            "gbc" | "cgb" => Some(System::GameBoyColor),
            _ => None,
        }
    }

    /// Emulator name stored with saves on the server, so other clients can tell them apart.
    pub fn emulator_tag(&self) -> &'static str {
        match self {
            System::Nes => "gameshelf-tetanes",
            System::GameBoy | System::GameBoyColor => "gameshelf-mizu",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, uniffi::Record)]
#[serde(rename_all = "camelCase")]
pub struct Platform {
    pub id: String,
    pub server_id: String,
    pub name: String,
    pub slug: String,
    pub game_count: u32,
    pub logo_url: Option<String>,
    /// Set when GameShelf can play this platform's games itself.
    pub system: Option<System>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, uniffi::Record)]
#[serde(rename_all = "camelCase")]
pub struct Game {
    /// `server_id/rom_id`, unique across servers.
    pub id: String,
    pub server_id: String,
    /// The id on the server.
    pub remote_id: String,
    pub platform_id: String,
    pub platform_name: String,
    pub platform_slug: String,
    pub title: String,
    pub file_name: String,
    pub size_bytes: u64,
    pub cover_url: Option<String>,
    pub summary: Option<String>,
    pub year: Option<i32>,
    /// RetroAchievements game id, when the game has achievements.
    pub ra_id: Option<i64>,
    pub system: Option<System>,
    /// More than one file (multi-disc, folders): download only, no built-in play.
    pub multi_file: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, uniffi::Enum)]
#[serde(rename_all = "camelCase")]
pub enum SaveKind {
    /// Battery save (SRAM), what the game itself writes.
    Save,
    /// Emulator snapshot.
    State,
}

/// A save file or save state stored on the server.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, uniffi::Record)]
#[serde(rename_all = "camelCase")]
pub struct RemoteSave {
    pub id: String,
    pub kind: SaveKind,
    pub file_name: String,
    pub size_bytes: u64,
    /// Unix milliseconds.
    pub updated_at: i64,
    pub emulator: Option<String>,
    pub download_url: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, uniffi::Record)]
#[serde(rename_all = "camelCase")]
pub struct Achievement {
    pub id: String,
    pub title: String,
    pub description: String,
    pub points: u32,
    pub badge_url: Option<String>,
    pub badge_locked_url: Option<String>,
    pub earned: bool,
    pub earned_hardcore: bool,
    /// Unix milliseconds.
    pub earned_at: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, uniffi::Record)]
#[serde(rename_all = "camelCase")]
pub struct GameDetail {
    pub game: Game,
    pub genres: Vec<String>,
    pub companies: Vec<String>,
    pub screenshots: Vec<String>,
    pub saves: Vec<RemoteSave>,
    pub states: Vec<RemoteSave>,
    pub achievements: Vec<Achievement>,
}

/// A row on the home screen ("Recently Added", "Favourites", ...).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, uniffi::Record)]
#[serde(rename_all = "camelCase")]
pub struct Shelf {
    pub id: String,
    pub title: String,
    pub games: Vec<Game>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, uniffi::Record)]
#[serde(rename_all = "camelCase")]
pub struct GamePage {
    pub games: Vec<Game>,
    pub total: u32,
    pub offset: u32,
}

/// The signed-in user, with RetroAchievements totals when linked.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, uniffi::Record)]
#[serde(rename_all = "camelCase")]
pub struct UserInfo {
    pub name: String,
    pub ra_user: Option<String>,
    pub achievements_earned: u32,
    pub games_with_achievements: u32,
}

/// What GameShelf keeps about a game on this device.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, uniffi::Record)]
#[serde(rename_all = "camelCase")]
pub struct LibraryEntry {
    pub game: Game,
    /// Unix milliseconds of the last start, or 0.
    #[serde(default)]
    pub last_played: i64,
    #[serde(default)]
    pub play_seconds: u64,
    /// The battery save as it was at the last sync with the server.
    #[serde(default)]
    pub save_sync: Option<SyncRecord>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, uniffi::Record)]
#[serde(rename_all = "camelCase")]
pub struct SyncRecord {
    pub remote_id: String,
    pub remote_updated_at: i64,
    /// Hash of the local file right after the sync.
    pub local_hash: String,
}
