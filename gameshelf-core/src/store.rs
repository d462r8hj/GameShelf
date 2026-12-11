//! What GameShelf keeps on the device: the server list and the library of
//! played and downloaded games, each a JSON file in the app's data folder.
//!
//! Folder layout under `data_dir`:
//! - `servers.json`, `library.json`
//! - `roms/<server>/<rom id>/<file>`
//! - `saves/<server>/<rom id>/<emulator>.srm` (battery saves)
//! - `states/<server>/<rom id>/<emulator>.state`
//! - `system/` (BIOS files for RetroArch cores)

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use crate::emu::write_atomically;
use crate::error::Result;
use crate::http::now_millis;
use crate::model::*;

fn load<T: serde::de::DeserializeOwned + Default>(path: &Path) -> T {
    std::fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

fn store<T: serde::Serialize>(path: &Path, value: &T) -> Result<()> {
    write_atomically(path, &serde_json::to_vec_pretty(value)?)
}

/// Folder-safe form of an id.
fn safe(id: &str) -> String {
    id.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

#[derive(uniffi::Object)]
pub struct ServerStore {
    path: PathBuf,
    servers: Mutex<Vec<ServerConfig>>,
}

#[uniffi::export]
impl ServerStore {
    #[uniffi::constructor]
    pub fn new(data_dir: String) -> Result<Arc<Self>> {
        std::fs::create_dir_all(&data_dir)?;
        let path = Path::new(&data_dir).join("servers.json");
        Ok(Arc::new(ServerStore {
            servers: Mutex::new(load(&path)),
            path,
        }))
    }

    pub fn servers(&self) -> Vec<ServerConfig> {
        self.servers.lock().map(|s| s.clone()).unwrap_or_default()
    }

    pub fn server(&self, id: String) -> Option<ServerConfig> {
        self.servers().into_iter().find(|s| s.id == id)
    }

    /// Adds the server, or replaces the one with the same id.
    pub fn save(&self, server: ServerConfig) -> Result<()> {
        let mut servers = self.servers.lock().map_err(|_| poisoned())?;
        match servers.iter_mut().find(|s| s.id == server.id) {
            Some(existing) => *existing = server,
            None => servers.push(server),
        }
        store(&self.path, &*servers)
    }

    pub fn remove(&self, id: String) -> Result<()> {
        let mut servers = self.servers.lock().map_err(|_| poisoned())?;
        servers.retain(|s| s.id != id);
        store(&self.path, &*servers)
    }

    /// A new id for a server being added.
    pub fn new_id(&self) -> String {
        uuid::Uuid::new_v4().to_string()
    }
}

fn poisoned() -> crate::error::CoreError {
    crate::error::CoreError::Io {
        detail: "store lock poisoned".into(),
    }
}

#[derive(uniffi::Object)]
pub struct GameLibrary {
    dir: PathBuf,
    entries: Mutex<BTreeMap<String, LibraryEntry>>,
}

#[uniffi::export]
impl GameLibrary {
    #[uniffi::constructor]
    pub fn new(data_dir: String) -> Result<Arc<Self>> {
        let dir = PathBuf::from(data_dir);
        std::fs::create_dir_all(&dir)?;
        let entries: Vec<LibraryEntry> = load(&dir.join("library.json"));
        Ok(Arc::new(GameLibrary {
            entries: Mutex::new(
                entries
                    .into_iter()
                    .map(|e| (e.game.id.clone(), e))
                    .collect(),
            ),
            dir,
        }))
    }

    pub fn entries(&self) -> Vec<LibraryEntry> {
        let mut list: Vec<LibraryEntry> = self
            .entries
            .lock()
            .map(|e| e.values().cloned().collect())
            .unwrap_or_default();
        list.sort_by(|a, b| {
            b.last_played
                .cmp(&a.last_played)
                .then(a.game.title.cmp(&b.game.title))
        });
        list
    }

    pub fn entry(&self, id: String) -> Option<LibraryEntry> {
        self.entries.lock().ok()?.get(&id).cloned()
    }

    /// Recently played games of the given servers, newest first.
    pub fn continue_playing(&self, server_ids: Vec<String>) -> Vec<LibraryEntry> {
        self.entries()
            .into_iter()
            .filter(|e| e.last_played > 0 && server_ids.contains(&e.game.server_id))
            .collect()
    }

    /// Adds the game, or refreshes its metadata keeping play time and sync state.
    pub fn add(&self, game: Game) -> Result<()> {
        self.update(&game.id.clone(), Some(game), |_| {})
    }

    pub fn mark_played(&self, game: Game, seconds: u64) -> Result<()> {
        self.update(&game.id.clone(), Some(game), |e| {
            e.last_played = now_millis();
            e.play_seconds += seconds;
        })
    }

    pub fn set_sync_record(&self, id: String, record: Option<SyncRecord>) -> Result<()> {
        self.update(&id, None, |e| e.save_sync = record)
    }

    pub fn remove(&self, id: String) -> Result<()> {
        let removed = {
            let mut entries = self.entries.lock().map_err(|_| poisoned())?;
            entries.remove(&id)
        };
        if let Some(entry) = removed {
            let _ = std::fs::remove_dir_all(self.rom_dir(&entry.game));
        }
        self.persist()
    }

    pub fn remove_server(&self, server_id: String) -> Result<()> {
        {
            let mut entries = self.entries.lock().map_err(|_| poisoned())?;
            entries.retain(|_, e| e.game.server_id != server_id);
        }
        for folder in ["roms", "saves", "states"] {
            let _ = std::fs::remove_dir_all(self.dir.join(folder).join(safe(&server_id)));
        }
        self.persist()
    }

    /// Where the game file is stored once downloaded.
    pub fn rom_path(&self, game: Game) -> String {
        let name = if game.file_name.is_empty() {
            "game".to_string()
        } else {
            game.file_name.replace('/', "_")
        };
        self.rom_dir(&game)
            .join(name)
            .to_string_lossy()
            .into_owned()
    }

    pub fn is_downloaded(&self, game: Game) -> bool {
        Path::new(&self.rom_path(game)).is_file()
    }

    pub fn remove_download(&self, game: Game) -> Result<()> {
        let _ = std::fs::remove_dir_all(self.rom_dir(&game));
        Ok(())
    }

    /// The battery save for a game and emulator (RetroArch's `.srm` naming).
    pub fn save_path(&self, game: Game, emulator: String) -> String {
        self.game_dir("saves", &game)
            .join(format!("{}.srm", safe(&emulator)))
            .to_string_lossy()
            .into_owned()
    }

    pub fn state_path(&self, game: Game, emulator: String) -> String {
        self.game_dir("states", &game)
            .join(format!("{}.state", safe(&emulator)))
            .to_string_lossy()
            .into_owned()
    }

    /// BIOS folder for RetroArch cores.
    pub fn system_dir(&self) -> String {
        self.dir.join("system").to_string_lossy().into_owned()
    }

    /// Bytes used by downloaded games.
    pub fn downloads_size(&self) -> u64 {
        dir_size(&self.dir.join("roms"))
    }

    /// Deletes downloaded games (saves and states stay). Returns the bytes freed.
    pub fn delete_all_downloads(&self) -> Result<u64> {
        let size = self.downloads_size();
        let _ = std::fs::remove_dir_all(self.dir.join("roms"));
        Ok(size)
    }
}

impl GameLibrary {
    fn rom_dir(&self, game: &Game) -> PathBuf {
        self.game_dir("roms", game)
    }

    fn game_dir(&self, kind: &str, game: &Game) -> PathBuf {
        self.dir
            .join(kind)
            .join(safe(&game.server_id))
            .join(safe(&game.remote_id))
    }

    fn update(
        &self,
        id: &str,
        game: Option<Game>,
        change: impl FnOnce(&mut LibraryEntry),
    ) -> Result<()> {
        {
            let mut entries = self.entries.lock().map_err(|_| poisoned())?;
            let entry = match (entries.get_mut(id), game) {
                (Some(entry), Some(game)) => {
                    entry.game = game;
                    entry
                }
                (Some(entry), None) => entry,
                (None, Some(game)) => entries.entry(id.to_string()).or_insert(LibraryEntry {
                    game,
                    last_played: 0,
                    play_seconds: 0,
                    save_sync: None,
                }),
                (None, None) => return Ok(()),
            };
            change(entry);
        }
        self.persist()
    }

    fn persist(&self) -> Result<()> {
        let list: Vec<LibraryEntry> = self
            .entries
            .lock()
            .map_err(|_| poisoned())?
            .values()
            .cloned()
            .collect();
        store(&self.dir.join("library.json"), &list)
    }
}

fn dir_size(path: &Path) -> u64 {
    let Ok(entries) = std::fs::read_dir(path) else {
        return 0;
    };
    entries
        .flatten()
        .map(|e| match e.file_type() {
            Ok(t) if t.is_dir() => dir_size(&e.path()),
            _ => e.metadata().map(|m| m.len()).unwrap_or(0),
        })
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game(id: &str) -> Game {
        Game {
            id: format!("s/{id}"),
            server_id: "s".into(),
            remote_id: id.into(),
            platform_id: "1".into(),
            platform_name: "NES".into(),
            platform_slug: "nes".into(),
            title: format!("Game {id}"),
            file_name: "a b.nes".into(),
            size_bytes: 10,
            cover_url: None,
            summary: None,
            year: None,
            ra_id: None,
            system: Some(System::Nes),
            multi_file: false,
        }
    }

    #[test]
    fn library_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().to_string_lossy().to_string();
        let library = GameLibrary::new(path.clone()).unwrap();
        library.add(game("1")).unwrap();
        library.mark_played(game("2"), 30).unwrap();
        library
            .set_sync_record(
                "s/2".into(),
                Some(SyncRecord {
                    remote_id: "9".into(),
                    remote_updated_at: 1,
                    local_hash: "h".into(),
                }),
            )
            .unwrap();
        let again = GameLibrary::new(path).unwrap();
        let entries = again.entries();
        assert_eq!(entries[0].game.id, "s/2");
        assert_eq!(entries[0].play_seconds, 30);
        assert!(entries[0].save_sync.is_some());
        assert_eq!(again.continue_playing(vec!["s".into()]).len(), 1);
        assert!(again.rom_path(game("1")).ends_with("roms/s/1/a b.nes"));
        assert!(
            again
                .save_path(game("1"), "fceumm".into())
                .ends_with("saves/s/1/fceumm.srm")
        );
    }

    #[test]
    fn servers_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().to_string_lossy().to_string();
        let store = ServerStore::new(path.clone()).unwrap();
        let server = ServerConfig {
            id: store.new_id(),
            kind: ServerKind::Romm,
            name: "Home".into(),
            url: "http://nas".into(),
            user: "me".into(),
        };
        store.save(server.clone()).unwrap();
        assert_eq!(ServerStore::new(path).unwrap().servers(), vec![server]);
    }
}
