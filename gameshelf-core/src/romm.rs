//! RomM (https://github.com/rommapp/romm), API 4.x and 5.x.
//!
//! Answers are read through `serde_json::Value` so that fields RomM adds,
//! renames or leaves out between versions do not break the client.

use std::collections::HashMap;
use std::sync::Arc;

use serde_json::Value;

use crate::error::{CoreError, Result};
use crate::http::{
    HttpHeader, HttpRequest, HttpTransport, api_url, basic_auth, parse_date, resolve, send,
    send_json,
};
use crate::model::*;

pub struct Romm {
    pub server: ServerConfig,
    pub secret: String,
    pub transport: Arc<dyn HttpTransport>,
}

const PAGE_SIZE: u32 = 60;

impl Romm {
    pub fn auth_headers(&self) -> Vec<HttpHeader> {
        let value = if self.server.user.trim().is_empty() {
            format!("Bearer {}", self.secret.trim())
        } else {
            basic_auth(self.server.user.trim(), &self.secret)
        };
        vec![HttpHeader {
            name: "Authorization".into(),
            value,
        }]
    }

    fn url(&self, path: &str, query: &[(&str, &str)]) -> Result<String> {
        api_url(&self.server.url, path, query)
    }

    fn get(&self, path: &str, query: &[(&str, &str)]) -> Result<Value> {
        let request = HttpRequest::get(self.url(path, query)?).headers(&self.auth_headers());
        send_json(&self.transport, request)
    }

    /// A path from the server ("/assets/...", "/api/...") or a full address.
    fn absolute(&self, path: &str) -> String {
        if path.starts_with("http://") || path.starts_with("https://") {
            return path.to_string();
        }
        let base = format!("{}/", self.server.url.trim_end_matches('/'));
        resolve(&base, path.trim_start_matches('/')).unwrap_or_else(|| path.to_string())
    }

    pub fn user(&self) -> Result<UserInfo> {
        let me = self.get("/api/users/me", &[])?;
        let progression = me.get("ra_progression");
        let results = progression
            .and_then(|p| p.get("results"))
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let earned = results
            .iter()
            .map(|r| {
                r.get("num_awarded")
                    .and_then(Value::as_u64)
                    .or_else(|| {
                        r.get("earned_achievements")
                            .and_then(Value::as_array)
                            .map(|a| a.len() as u64)
                    })
                    .unwrap_or(0)
            })
            .sum::<u64>();
        Ok(UserInfo {
            name: str_of(&me, "username").unwrap_or_default(),
            ra_user: str_of(&me, "ra_username").filter(|s| !s.is_empty()),
            achievements_earned: earned as u32,
            games_with_achievements: results.len() as u32,
        })
    }

    pub fn validate(&self) -> Result<()> {
        self.user().map(|_| ())
    }

    pub fn platforms(&self) -> Result<Vec<Platform>> {
        let value = self.get("/api/platforms", &[])?;
        let mut platforms: Vec<Platform> = value
            .as_array()
            .map(|a| a.iter().filter_map(|p| self.platform(p)).collect())
            .unwrap_or_default();
        platforms.retain(|p| p.game_count > 0);
        platforms.sort_by(|a, b| {
            b.system
                .is_some()
                .cmp(&a.system.is_some())
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
        Ok(platforms)
    }

    fn platform(&self, value: &Value) -> Option<Platform> {
        let id = id_of(value, "id")?;
        let slug = str_of(value, "slug")
            .or_else(|| str_of(value, "fs_slug"))
            .unwrap_or_default();
        let name = str_of(value, "custom_name")
            .filter(|s| !s.is_empty())
            .or_else(|| str_of(value, "display_name"))
            .or_else(|| str_of(value, "name"))
            .unwrap_or_else(|| slug.clone());
        Some(Platform {
            id,
            server_id: self.server.id.clone(),
            name,
            system: System::from_slug(&slug),
            logo_url: str_of(value, "url_logo").filter(|s| !s.is_empty()),
            game_count: value.get("rom_count").and_then(Value::as_u64).unwrap_or(0) as u32,
            slug,
        })
    }

    pub fn game(&self, value: &Value) -> Option<Game> {
        let remote_id = id_of(value, "id")?;
        let slug = str_of(value, "platform_slug")
            .or_else(|| str_of(value, "platform_fs_slug"))
            .unwrap_or_default();
        let file_name = str_of(value, "fs_name").unwrap_or_default();
        let files = value
            .get("files")
            .and_then(Value::as_array)
            .map(Vec::len)
            .unwrap_or(1);
        let multi_file = value.get("multi").and_then(Value::as_bool).unwrap_or(false) || files > 1;
        let extension = str_of(value, "fs_extension").unwrap_or_default();
        let system = if multi_file {
            None
        } else {
            System::from_slug(&slug).or_else(|| System::from_extension(&extension))
        };
        let cover = str_of(value, "path_cover_large")
            .or_else(|| str_of(value, "path_cover_small"))
            .filter(|s| !s.is_empty())
            .map(|p| self.absolute(&p))
            .or_else(|| str_of(value, "url_cover").filter(|s| !s.is_empty()));
        let year = value
            .get("metadatum")
            .and_then(|m| m.get("first_release_date"))
            .and_then(Value::as_i64)
            .and_then(year_from_millis);
        let platform_name = str_of(value, "platform_custom_name")
            .filter(|s| !s.is_empty())
            .or_else(|| str_of(value, "platform_display_name"))
            .or_else(|| str_of(value, "platform_name"))
            .unwrap_or_else(|| slug.clone());
        Some(Game {
            id: format!("{}/{}", self.server.id, remote_id),
            server_id: self.server.id.clone(),
            platform_id: id_of(value, "platform_id").unwrap_or_default(),
            platform_name,
            platform_slug: slug,
            title: str_of(value, "name")
                .filter(|s| !s.is_empty())
                .or_else(|| str_of(value, "fs_name_no_tags"))
                .unwrap_or_else(|| file_name.clone()),
            file_name,
            size_bytes: value
                .get("fs_size_bytes")
                .and_then(Value::as_u64)
                .unwrap_or(0),
            cover_url: cover,
            summary: str_of(value, "summary").filter(|s| !s.trim().is_empty()),
            year,
            ra_id: value.get("ra_id").and_then(Value::as_i64),
            system,
            multi_file,
            remote_id,
        })
    }

    fn page(&self, query: &[(&str, &str)], offset: u32) -> Result<GamePage> {
        let limit = PAGE_SIZE.to_string();
        let offset_text = offset.to_string();
        let mut q = query.to_vec();
        q.push(("limit", &limit));
        q.push(("offset", &offset_text));
        let value = self.get("/api/roms", &q)?;
        // RomM 3.x answered with a plain list, 4.x and later with a page.
        let (items, total) = match &value {
            Value::Array(items) => (items.clone(), items.len() as u32),
            _ => (
                value
                    .get("items")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default(),
                value.get("total").and_then(Value::as_u64).unwrap_or(0) as u32,
            ),
        };
        Ok(GamePage {
            games: items.iter().filter_map(|g| self.game(g)).collect(),
            total,
            offset,
        })
    }

    pub fn games(&self, platform_id: &str, offset: u32) -> Result<GamePage> {
        self.page(
            &[
                ("platform_id", platform_id),
                ("order_by", "name"),
                ("order_dir", "asc"),
            ],
            offset,
        )
    }

    pub fn search(&self, query: &str) -> Result<Vec<Game>> {
        Ok(self
            .page(&[("search_term", query), ("order_by", "name")], 0)?
            .games)
    }

    pub fn home_shelves(&self) -> Result<Vec<Shelf>> {
        type Query<'a> = &'a [(&'a str, &'a str)];
        let definitions: [(&str, &str, Query); 3] = [
            (
                "recent",
                "Recently Added",
                &[("order_by", "created_at"), ("order_dir", "desc")],
            ),
            ("favourites", "Favourites", &[("favourite", "true")]),
            (
                "achievements",
                "With Achievements",
                &[("has_ra", "true"), ("order_by", "name")],
            ),
        ];
        let mut shelves = Vec::new();
        let mut first_error = None;
        for (id, title, query) in definitions {
            match self.page(query, 0) {
                Ok(page) if !page.games.is_empty() => shelves.push(Shelf {
                    id: id.into(),
                    title: title.into(),
                    games: page.games.into_iter().take(20).collect(),
                }),
                Ok(_) => {}
                // Older servers reject filters they do not know: skip that shelf.
                Err(error) => {
                    first_error.get_or_insert(error);
                }
            }
        }
        match (shelves.is_empty(), first_error) {
            (true, Some(error)) => Err(error),
            _ => Ok(shelves),
        }
    }

    pub fn detail(&self, game: &Game) -> Result<GameDetail> {
        let value = self.get(&format!("/api/roms/{}", game.remote_id), &[])?;
        let game = self.game(&value).unwrap_or_else(|| game.clone());
        let ra = value.get("merged_ra_metadata");
        let earned = if game.ra_id.is_some() && ra.is_some() {
            self.earned_achievements(game.ra_id).unwrap_or_default()
        } else {
            HashMap::new()
        };
        let achievements = ra
            .and_then(|r| r.get("achievements"))
            .and_then(Value::as_array)
            .map(|list| {
                list.iter()
                    .filter_map(|a| {
                        let id = id_of(a, "ra_id").or_else(|| id_of(a, "badge_id"))?;
                        let won = earned.get(&id);
                        Some(Achievement {
                            title: str_of(a, "title").unwrap_or_default(),
                            description: str_of(a, "description").unwrap_or_default(),
                            points: a.get("points").and_then(Value::as_u64).unwrap_or(0) as u32,
                            badge_url: str_of(a, "badge_url")
                                .or_else(|| str_of(a, "badge_path"))
                                .map(|p| self.absolute(&p)),
                            badge_locked_url: str_of(a, "badge_url_lock")
                                .or_else(|| str_of(a, "badge_path_lock"))
                                .map(|p| self.absolute(&p)),
                            earned: won.is_some(),
                            earned_hardcore: won.is_some_and(|w| w.1),
                            earned_at: won.and_then(|w| w.0),
                            id,
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        let names = |key: &str| -> Vec<String> {
            value
                .get("metadatum")
                .and_then(|m| m.get(key))
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(|v| v.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default()
        };
        let screenshots = value
            .get("merged_screenshots")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .map(|p| self.absolute(p))
                    .collect()
            })
            .unwrap_or_default();
        Ok(GameDetail {
            genres: names("genres"),
            companies: names("companies"),
            screenshots,
            saves: self.saves_in(&value, "user_saves", SaveKind::Save),
            states: self.saves_in(&value, "user_states", SaveKind::State),
            achievements,
            game,
        })
    }

    /// Achievement id → (date, hardcore) for one game, from the user's RA progression.
    fn earned_achievements(
        &self,
        ra_id: Option<i64>,
    ) -> Result<HashMap<String, (Option<i64>, bool)>> {
        let Some(ra_id) = ra_id else {
            return Ok(HashMap::new());
        };
        let me = self.get("/api/users/me", &[])?;
        let mut map = HashMap::new();
        let results = me
            .get("ra_progression")
            .and_then(|p| p.get("results"))
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        for game in results {
            if game.get("rom_ra_id").and_then(Value::as_i64) != Some(ra_id) {
                continue;
            }
            for a in game
                .get("earned_achievements")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default()
            {
                if let Some(id) = id_of(&a, "id") {
                    let hardcore = str_of(&a, "date_hardcore").is_some_and(|d| !d.is_empty());
                    let date = str_of(&a, "date").and_then(|d| parse_date(&d));
                    map.insert(id, (date, hardcore));
                }
            }
        }
        Ok(map)
    }

    fn saves_in(&self, rom: &Value, key: &str, kind: SaveKind) -> Vec<RemoteSave> {
        let mut saves: Vec<RemoteSave> = rom
            .get(key)
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(|s| self.save(s, kind)).collect())
            .unwrap_or_default();
        saves.sort_by_key(|s| std::cmp::Reverse(s.updated_at));
        saves
    }

    fn save(&self, value: &Value, kind: SaveKind) -> Option<RemoteSave> {
        let id = id_of(value, "id")?;
        let file_name = str_of(value, "file_name").unwrap_or_default();
        let collection = match kind {
            SaveKind::Save => "saves",
            SaveKind::State => "states",
        };
        let download = str_of(value, "download_path")
            .filter(|p| !p.is_empty())
            .map(|p| self.absolute(&p))
            .unwrap_or_else(|| self.absolute(&format!("/api/{collection}/{id}/content")));
        Some(RemoteSave {
            id,
            kind,
            size_bytes: value
                .get("file_size_bytes")
                .and_then(Value::as_u64)
                .unwrap_or(0),
            updated_at: str_of(value, "updated_at")
                .and_then(|d| parse_date(&d))
                .unwrap_or(0),
            emulator: str_of(value, "emulator").filter(|s| !s.is_empty()),
            download_url: download,
            file_name,
        })
    }

    pub fn rom_request(&self, game: &Game) -> Result<HttpRequest> {
        let name = percent_encoding::utf8_percent_encode(
            &game.file_name,
            percent_encoding::NON_ALPHANUMERIC,
        )
        .to_string();
        Ok(HttpRequest::get(
            self.url(&format!("/api/roms/{}/content/{name}", game.remote_id), &[])?,
        )
        .headers(&self.auth_headers()))
    }

    pub fn download(&self, url: &str) -> Result<Vec<u8>> {
        let request = HttpRequest::get(url).headers(&self.auth_headers());
        Ok(send(&self.transport, request)?.body)
    }

    /// Uploads a save or state. With `existing` the server's copy is replaced.
    pub fn upload(
        &self,
        game: &Game,
        kind: SaveKind,
        file_name: &str,
        data: Vec<u8>,
        emulator: &str,
        existing: Option<&str>,
    ) -> Result<RemoteSave> {
        let (collection, field) = match kind {
            SaveKind::Save => ("saves", "saveFile"),
            SaveKind::State => ("states", "stateFile"),
        };
        let (method, url) = match existing {
            Some(id) => (
                "PUT",
                self.url(
                    &format!("/api/{collection}/{id}"),
                    &[("emulator", emulator)],
                )?,
            ),
            None => (
                "POST",
                self.url(
                    &format!("/api/{collection}"),
                    &[("rom_id", &game.remote_id), ("emulator", emulator)],
                )?,
            ),
        };
        let boundary = format!("GameShelf{}", uuid::Uuid::new_v4().simple());
        let mut request = HttpRequest::new(method, url)
            .headers(&self.auth_headers())
            .header(
                "Content-Type",
                format!("multipart/form-data; boundary={boundary}"),
            )
            .header("Accept", "application/json");
        request.body = Some(multipart(&boundary, field, file_name, &data));
        let response = send(&self.transport, request)?;
        let value: Value = serde_json::from_slice(&response.body)?;
        self.save(&value, kind).ok_or_else(|| CoreError::Parse {
            detail: "save without id".into(),
        })
    }
}

pub fn multipart(boundary: &str, field: &str, file_name: &str, data: &[u8]) -> Vec<u8> {
    let safe_name = file_name.replace(['"', '\r', '\n'], "_");
    let mut body = format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"{field}\"; filename=\"{safe_name}\"\r\nContent-Type: application/octet-stream\r\n\r\n"
    )
    .into_bytes();
    body.extend_from_slice(data);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    body
}

fn str_of(value: &Value, key: &str) -> Option<String> {
    value.get(key).and_then(Value::as_str).map(str::to_string)
}

/// Ids come as numbers or strings depending on the field and version.
fn id_of(value: &Value, key: &str) -> Option<String> {
    match value.get(key)? {
        Value::Number(n) => Some(n.to_string()),
        Value::String(s) if !s.is_empty() => Some(s.clone()),
        _ => None,
    }
}

fn year_from_millis(millis: i64) -> Option<i32> {
    use chrono::{Datelike, TimeZone, Utc};
    // IGDB sends seconds in some RomM versions, milliseconds in others.
    let millis = if millis.abs() < 100_000_000_000 {
        millis * 1000
    } else {
        millis
    };
    Utc.timestamp_millis_opt(millis).single().map(|d| d.year())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::http::HttpResponse;
    use std::sync::Mutex;

    struct Fake {
        answers: Vec<(&'static str, &'static str)>,
        seen: Mutex<Vec<HttpRequest>>,
    }

    impl HttpTransport for Fake {
        fn send(&self, request: HttpRequest) -> Result<HttpResponse> {
            self.seen.lock().unwrap().push(request.clone());
            let body = self
                .answers
                .iter()
                .find(|(path, _)| request.url.contains(path))
                .map(|(_, body)| *body)
                .unwrap_or("{}");
            Ok(HttpResponse {
                status: 200,
                url: request.url,
                headers: vec![],
                body: body.as_bytes().to_vec(),
            })
        }
    }

    fn romm(answers: Vec<(&'static str, &'static str)>) -> (Romm, Arc<Fake>) {
        let fake = Arc::new(Fake {
            answers,
            seen: Mutex::new(vec![]),
        });
        let server = ServerConfig {
            id: "s1".into(),
            kind: ServerKind::Romm,
            name: "Home".into(),
            url: "http://nas:8080/".into(),
            user: "admin".into(),
        };
        (
            Romm {
                server,
                secret: "pw".into(),
                transport: fake.clone(),
            },
            fake,
        )
    }

    const ROM: &str = r#"{"id": 7, "platform_id": 3, "platform_slug": "gbc", "platform_display_name": "Game Boy Color",
        "name": "Zelda", "fs_name": "Zelda (E).gbc", "fs_extension": "gbc", "fs_size_bytes": 1048576,
        "path_cover_large": "/assets/romm/resources/roms/3/7/cover/big.png", "ra_id": 42,
        "metadatum": {"first_release_date": 912470400000, "genres": ["Adventure"], "companies": ["Nintendo"]},
        "files": [{"id": 1}],
        "merged_screenshots": ["/assets/romm/resources/roms/3/7/screenshots/0.jpg"],
        "merged_ra_metadata": {"achievements": [
            {"ra_id": 100, "title": "First", "description": "d", "points": 5, "badge_url": "https://media.retroachievements.org/Badge/1.png"},
            {"ra_id": 101, "title": "Second", "description": "e", "points": 10}]},
        "user_saves": [
            {"id": 11, "file_name": "a.sav", "file_size_bytes": 8192, "updated_at": "2026-01-01T00:00:00Z", "emulator": "x", "download_path": "/api/saves/11/content/a.sav"},
            {"id": 12, "file_name": "b.sav", "file_size_bytes": 8192, "updated_at": "2026-02-01T00:00:00Z"}],
        "user_states": []}"#;

    const ME: &str = r#"{"username": "admin", "ra_username": "raph", "ra_progression": {"total": 1, "results": [
        {"rom_ra_id": 42, "num_awarded": 1, "earned_achievements": [{"id": "100", "date": "2026-01-02T00:00:00Z", "date_hardcore": ""}]}]}}"#;

    #[test]
    fn parses_game_detail_with_achievements() {
        let (client, fake) = romm(vec![("/api/roms/7", ROM), ("/api/users/me", ME)]);
        let game = client.game(&serde_json::from_str(ROM).unwrap()).unwrap();
        assert_eq!(game.id, "s1/7");
        assert_eq!(game.system, Some(System::GameBoyColor));
        assert_eq!(game.year, Some(1998));
        assert_eq!(
            game.cover_url.as_deref(),
            Some("http://nas:8080/assets/romm/resources/roms/3/7/cover/big.png")
        );
        let detail = client.detail(&game).unwrap();
        assert_eq!(detail.achievements.len(), 2);
        assert!(detail.achievements[0].earned);
        assert!(!detail.achievements[0].earned_hardcore);
        assert!(!detail.achievements[1].earned);
        assert_eq!(detail.saves[0].id, "12", "newest save first");
        assert_eq!(
            detail.saves[0].download_url,
            "http://nas:8080/api/saves/12/content"
        );
        assert_eq!(
            detail.saves[1].download_url,
            "http://nas:8080/api/saves/11/content/a.sav"
        );
        assert_eq!(detail.genres, vec!["Adventure"]);
        let seen = fake.seen.lock().unwrap();
        assert_eq!(seen[0].headers[0].value, "Basic YWRtaW46cHc=");
    }

    #[test]
    fn pages_and_old_list_answers() {
        let (client, fake) = romm(vec![(
            "/api/roms",
            r#"{"items": [{"id": 1, "name": "A", "platform_slug": "nes", "fs_name": "a.nes"}], "total": 99}"#,
        )]);
        let page = client.games("3", 60).unwrap();
        assert_eq!(page.total, 99);
        assert_eq!(page.games[0].system, Some(System::Nes));
        assert!(
            fake.seen.lock().unwrap()[0].url.ends_with(
                "/api/roms?limit=60&offset=60&order_by=name&order_dir=asc&platform_id=3"
            )
        );
        let (client, _) = romm(vec![("/api/roms", r#"[{"id": 1, "name": "A"}]"#)]);
        assert_eq!(client.search("a").unwrap().len(), 1);
    }

    #[test]
    fn upload_is_multipart() {
        let (client, fake) = romm(vec![(
            "/api/saves",
            r#"{"id": 5, "file_name": "z.sav", "updated_at": "2026-03-01T00:00:00Z"}"#,
        )]);
        let game = client.game(&serde_json::from_str(ROM).unwrap()).unwrap();
        let save = client
            .upload(
                &game,
                SaveKind::Save,
                "z.sav",
                vec![1, 2, 3],
                "gambatte",
                None,
            )
            .unwrap();
        assert_eq!(save.id, "5");
        let seen = fake.seen.lock().unwrap();
        assert_eq!(seen[0].method, "POST");
        assert!(seen[0].url.contains("rom_id=7"));
        assert!(seen[0].url.contains("emulator=gambatte"));
        let body = String::from_utf8_lossy(seen[0].body.as_ref().unwrap()).to_string();
        assert!(body.contains("name=\"saveFile\"; filename=\"z.sav\""));
    }

    #[test]
    fn token_auth_without_user() {
        let (mut client, _) = romm(vec![]);
        client.server.user = String::new();
        client.secret = "rmm_abc".into();
        assert_eq!(client.auth_headers()[0].value, "Bearer rmm_abc");
    }
}
