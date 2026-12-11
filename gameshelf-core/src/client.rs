//! One client per configured server. Calls block; apps call them off the main thread.

use std::path::Path;
use std::sync::Arc;

use crate::error::{CoreError, Result};
use crate::hash::file_hash;
use crate::http::{HttpHeader, HttpRequest, HttpTransport};
use crate::model::*;
use crate::romm::Romm;

enum Backend {
    Romm(Romm),
}

#[derive(uniffi::Object)]
pub struct ServerClient {
    server: ServerConfig,
    backend: Backend,
}

#[uniffi::export]
impl ServerClient {
    /// `secret` is the password, or an API token when `server.user` is empty.
    #[uniffi::constructor]
    pub fn new(
        server: ServerConfig,
        secret: String,
        transport: Arc<dyn HttpTransport>,
    ) -> Arc<Self> {
        let backend = match server.kind {
            ServerKind::Romm => Backend::Romm(Romm {
                server: server.clone(),
                secret,
                transport,
            }),
        };
        Arc::new(ServerClient { server, backend })
    }

    pub fn server(&self) -> ServerConfig {
        self.server.clone()
    }

    /// Headers needed for any request to this server (covers, downloads).
    pub fn auth_headers(&self) -> Vec<HttpHeader> {
        match &self.backend {
            Backend::Romm(c) => c.auth_headers(),
        }
    }

    pub fn validate(&self) -> Result<()> {
        match &self.backend {
            Backend::Romm(c) => c.validate(),
        }
    }

    pub fn user(&self) -> Result<UserInfo> {
        match &self.backend {
            Backend::Romm(c) => c.user(),
        }
    }

    pub fn home_shelves(&self) -> Result<Vec<Shelf>> {
        match &self.backend {
            Backend::Romm(c) => c.home_shelves(),
        }
    }

    pub fn platforms(&self) -> Result<Vec<Platform>> {
        match &self.backend {
            Backend::Romm(c) => c.platforms(),
        }
    }

    pub fn games(&self, platform_id: String, offset: u32) -> Result<GamePage> {
        match &self.backend {
            Backend::Romm(c) => c.games(&platform_id, offset),
        }
    }

    pub fn search(&self, query: String) -> Result<Vec<Game>> {
        if query.trim().is_empty() {
            return Ok(vec![]);
        }
        match &self.backend {
            Backend::Romm(c) => c.search(query.trim()),
        }
    }

    /// Details with saves, states and achievements.
    pub fn detail(&self, game: Game) -> Result<GameDetail> {
        match &self.backend {
            Backend::Romm(c) => c.detail(&game),
        }
    }

    /// The request that downloads the game file (the app runs it, for progress).
    pub fn rom_request(&self, game: Game) -> Result<HttpRequest> {
        match &self.backend {
            Backend::Romm(c) => c.rom_request(&game),
        }
    }

    /// Downloads a save or state from the server to `path`.
    pub fn download_save(&self, save: RemoteSave, path: String) -> Result<String> {
        let bytes = match &self.backend {
            Backend::Romm(c) => c.download(&save.download_url)?,
        };
        crate::emu::write_atomically(Path::new(&path), &bytes)?;
        Ok(crate::hash::fnv1a(&bytes))
    }

    /// Uploads the file at `path` as a save or state of `game`.
    pub fn upload_save(
        &self,
        game: Game,
        kind: SaveKind,
        path: String,
        emulator: String,
        replace: Option<String>,
    ) -> Result<RemoteSave> {
        let data = std::fs::read(&path)?;
        if data.is_empty() {
            return Err(CoreError::Invalid {
                detail: "empty save file".into(),
            });
        }
        let file_name = Path::new(&path)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("save.srm")
            .to_string();
        match &self.backend {
            Backend::Romm(c) => {
                c.upload(&game, kind, &file_name, data, &emulator, replace.as_deref())
            }
        }
    }
}

/// Hash of a local save file, for [`crate::plan_save_sync`]. `None` when there is no file.
#[uniffi::export]
pub fn save_file_hash(path: String) -> Option<String> {
    file_hash(Path::new(&path))
}

/// Cleans up what the user typed: adds `http://` when there is no scheme and
/// drops a trailing slash.
#[uniffi::export]
pub fn normalize_server_url(input: String) -> String {
    let trimmed = input.trim().trim_end_matches('/');
    if trimmed.contains("://") {
        trimmed.to_string()
    } else {
        format!("http://{trimmed}")
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn normalizes() {
        assert_eq!(
            super::normalize_server_url(" nas:8080/ ".into()),
            "http://nas:8080"
        );
        assert_eq!(
            super::normalize_server_url("https://romm.example".into()),
            "https://romm.example"
        );
    }
}
