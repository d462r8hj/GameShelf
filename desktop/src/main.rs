//! GameShelf for Linux (Steam Deck, Steam Frame), Windows and macOS.
//!
//! A big-screen app for the controller, like Steam's own game mode: tabs
//! switch with the shoulder buttons, the D-pad moves the selection, A opens
//! and B goes back. The library, save sync and emulation are the same Rust
//! core the iOS app uses.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod input;
mod jobs;
mod player;

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align, Color32, CornerRadius, FontId, Layout, RichText, Sense, Stroke, TextureHandle,
    TextureOptions, Vec2,
};
use gameshelf_core::{
    CoreError, CoreTarget, Game, GameDetail, GameLibrary, HttpHeader, PerformanceTier, Platform,
    RemoteSave, ServerClient, ServerConfig, ServerKind, ServerStore, Shelf, UserInfo,
    cores_for_device, native_system_for_file, normalize_server_url,
};

use input::{Input, Nav};
use jobs::{Emulator, Jobs, Msg, installed_core, usable_cores};
use player::Player;

const ACCENT: Color32 = Color32::from_rgb(163, 138, 255);
const CARD: Vec2 = Vec2::new(168.0, 270.0);
const COVER_H: f32 = 224.0;
const GAP: f32 = 18.0;

pub fn describe(error: &CoreError) -> String {
    match error {
        CoreError::Network { detail } => format!("Server nicht erreichbar ({detail})"),
        CoreError::Unauthorized => "Anmeldung fehlgeschlagen: Name oder Passwort prüfen".into(),
        CoreError::Forbidden => "Keine Berechtigung".into(),
        CoreError::NotFound { .. } => "Nicht gefunden".into(),
        CoreError::UnsupportedSystem => "Für diese Plattform gibt es keinen Emulator".into(),
        CoreError::Emulator { detail } => format!("Emulator: {detail}"),
        other => other.to_string(),
    }
}

fn main() -> eframe::Result {
    let fullscreen = std::env::args().any(|a| a == "--fullscreen")
        || std::env::var_os("SteamGamepadUI").is_some()
        || std::env::var_os("SteamDeck").is_some();
    let viewport = egui::ViewportBuilder::default()
        .with_title("GameShelf")
        .with_app_id("de.raphaelhenkel.GameShelf")
        .with_inner_size([1280.0, 800.0])
        .with_min_inner_size([720.0, 450.0])
        .with_fullscreen(fullscreen)
        .with_icon(icon());
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    eframe::run_native(
        "GameShelf",
        options,
        Box::new(|cc| Ok(Box::new(App::new(&cc.egui_ctx)))),
    )
}

fn icon() -> egui::IconData {
    // macOS shows the window icon in the Dock: use the rounded macOS shape there.
    #[cfg(target_os = "macos")]
    let bytes = include_bytes!("../../docs/icon-macos.png").as_slice();
    #[cfg(not(target_os = "macos"))]
    let bytes = include_bytes!("../../docs/icon.png").as_slice();
    let image = image::load_from_memory(bytes)
        .map(|i| i.thumbnail(256, 256).to_rgba8())
        .ok();
    match image {
        Some(i) => egui::IconData {
            width: i.width(),
            height: i.height(),
            rgba: i.into_raw(),
        },
        None => egui::IconData::default(),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tab {
    Home,
    Library,
    Platforms,
    Search,
    Settings,
}

const TABS: [(Tab, &str); 5] = [
    (Tab::Home, "Jetzt spielen"),
    (Tab::Library, "Bibliothek"),
    (Tab::Platforms, "Plattformen"),
    (Tab::Search, "Suche"),
    (Tab::Settings, "Einstellungen"),
];

#[derive(Clone)]
enum Screen {
    Platform(Platform),
    Detail(Game),
}

#[derive(Clone)]
enum Item {
    Game(Game),
    Platform(Platform),
    Button(Action, String),
}

#[derive(Clone, PartialEq)]
enum Action {
    Play,
    Download,
    DeleteDownload,
    Back,
    Emulator(String),
    SaveServer,
    RemoveServer(String),
    LoadCores,
    Search,
    Refresh,
    Quit,
}

struct Row {
    title: Option<String>,
    items: Vec<Item>,
}

#[derive(Default, Clone, Copy, PartialEq)]
struct Selection {
    row: usize,
    col: usize,
}

#[derive(Default)]
struct Editor {
    name: String,
    url: String,
    user: String,
    secret: String,
}

struct PlatformGames {
    games: Vec<Game>,
    total: u32,
    loading: bool,
}

struct Toast {
    text: String,
    error: bool,
    since: Instant,
}

struct App {
    data: PathBuf,
    servers: Arc<ServerStore>,
    library: Arc<GameLibrary>,
    clients: HashMap<String, Arc<ServerClient>>,
    secrets: HashMap<String, String>,
    jobs: Jobs,
    rx: Receiver<Msg>,
    input: Input,

    tab: Tab,
    stack: Vec<Screen>,
    selections: HashMap<String, Selection>,
    moved: bool,
    columns: usize,

    shelves: HashMap<String, Vec<Shelf>>,
    users: HashMap<String, UserInfo>,
    platforms: HashMap<String, Vec<Platform>>,
    platform_games: HashMap<String, PlatformGames>,
    query: String,
    results: Vec<Game>,
    searched: Option<String>,
    details: HashMap<String, GameDetail>,
    covers: HashMap<String, Option<TextureHandle>>,
    requested: HashSet<String>,
    preferred: HashMap<String, String>,
    states: Arc<Mutex<HashMap<String, String>>>,

    editor: Editor,
    busy: Option<String>,
    toasts: Vec<Toast>,
    conflict: Option<(Game, Emulator, RemoteSave, usize)>,
    player: Option<Player>,
}

fn data_dir() -> PathBuf {
    std::env::var_os("GAMESHELF_DATA")
        .map(PathBuf::from)
        .or_else(|| dirs::data_dir().map(|d| d.join("GameShelf")))
        .unwrap_or_else(|| PathBuf::from("GameShelf"))
}

impl App {
    fn new(ctx: &egui::Context) -> App {
        style(ctx);
        let data = data_dir();
        let _ = std::fs::create_dir_all(&data);
        let dir = data.to_string_lossy().to_string();
        let servers = ServerStore::new(dir.clone()).expect("server list");
        let library = GameLibrary::new(dir).expect("library");
        let (jobs, rx) = Jobs::new(ctx.clone(), library.clone(), data.clone());
        let secrets: HashMap<String, String> = std::fs::read(data.join("secrets.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        let preferred: HashMap<String, String> = std::fs::read(data.join("emulators.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        let mut app = App {
            data,
            servers,
            library,
            clients: HashMap::new(),
            secrets,
            jobs,
            rx,
            input: Input::new(),
            tab: Tab::Home,
            stack: Vec::new(),
            selections: HashMap::new(),
            moved: false,
            columns: 5,
            shelves: HashMap::new(),
            users: HashMap::new(),
            platforms: HashMap::new(),
            platform_games: HashMap::new(),
            query: String::new(),
            results: Vec::new(),
            searched: None,
            details: HashMap::new(),
            covers: HashMap::new(),
            requested: HashSet::new(),
            preferred,
            states: Arc::new(Mutex::new(HashMap::new())),
            editor: Editor::default(),
            busy: None,
            toasts: Vec::new(),
            conflict: None,
            player: None,
        };
        for server in app.servers.servers() {
            let secret = app.secrets.get(&server.id).cloned().unwrap_or_default();
            let client = app.jobs.client(server.clone(), secret);
            app.clients.insert(server.id.clone(), client);
        }
        if app.clients.is_empty() {
            app.tab = Tab::Settings;
        }
        app.refresh();
        app
    }

    fn refresh(&mut self) {
        for client in self.clients.values() {
            self.jobs.load_home(client.clone());
            self.jobs.load_platforms(client.clone());
        }
    }

    fn write_json<T: serde::Serialize>(&self, name: &str, value: &T) {
        let path = self.data.join(name);
        if let Ok(bytes) = serde_json::to_vec_pretty(value) {
            let _ = std::fs::write(&path, bytes);
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
            }
        }
    }

    fn toast(&mut self, text: impl Into<String>, error: bool) {
        self.toasts.push(Toast {
            text: text.into(),
            error,
            since: Instant::now(),
        });
    }

    fn client(&self, game: &Game) -> Option<Arc<ServerClient>> {
        self.clients.get(&game.server_id).cloned()
    }

    fn headers(&self, server_id: &str) -> Vec<HttpHeader> {
        self.clients
            .get(server_id)
            .map(|c| c.auth_headers())
            .unwrap_or_default()
    }

    fn handle(&mut self, ctx: &egui::Context) {
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                Msg::Status(text) => self.toast(text, false),
                Msg::Error(text) => self.toast(text, true),
                Msg::Busy(text) => self.busy = text,
                Msg::ServerSaved(server, secret) => {
                    let _ = self.servers.save(server.clone());
                    self.secrets.insert(server.id.clone(), secret.clone());
                    self.write_json("secrets.json", &self.secrets);
                    let client = self.jobs.client(server.clone(), secret);
                    self.clients.insert(server.id.clone(), client);
                    self.editor = Editor::default();
                    self.toast(format!("{} verbunden", server.name), false);
                    self.refresh();
                    self.tab = Tab::Home;
                }
                Msg::Shelves(id, shelves) => {
                    self.shelves.insert(id, shelves);
                }
                Msg::User(id, user) => {
                    self.users.insert(id, user);
                }
                Msg::Platforms(id, list) => {
                    self.platforms.insert(id, list);
                }
                Msg::Games(platform, page) => {
                    let entry = self
                        .platform_games
                        .entry(platform)
                        .or_insert(PlatformGames {
                            games: Vec::new(),
                            total: 0,
                            loading: false,
                        });
                    if page.offset as usize == entry.games.len() {
                        entry.games.extend(page.games);
                    }
                    entry.total = page.total;
                    entry.loading = false;
                }
                Msg::Search(query, games) => {
                    self.searched = Some(query);
                    self.results = games;
                }
                Msg::Detail(detail) => {
                    self.details.insert(detail.game.id.clone(), *detail);
                }
                Msg::Cover(url, image) => {
                    let texture = image.map(|i| ctx.load_texture(&url, i, TextureOptions::LINEAR));
                    self.covers.insert(url, texture);
                }
                Msg::Conflict(game, emulator, remote) => {
                    self.conflict = Some((game, emulator, remote, 0));
                }
                Msg::Ready(game, emulator) => self.start(game, emulator),
                Msg::CoresChanged => {}
            }
        }
        self.toasts
            .retain(|t| t.since.elapsed() < Duration::from_secs(5));
        if !self.toasts.is_empty() {
            ctx.request_repaint_after(Duration::from_millis(500));
        }
    }

    fn start(&mut self, game: Game, emulator: Emulator) {
        let tag = emulator.tag();
        let rom = self.library.rom_path(game.clone());
        let save = self.library.save_path(game.clone(), tag.clone());
        let state = self.library.state_path(game.clone(), tag);
        for path in [&save, &state] {
            if let Some(parent) = std::path::Path::new(path).parent() {
                let _ = std::fs::create_dir_all(parent);
            }
        }
        let _ = self.library.add(game.clone());
        match Player::open(game, emulator, rom, save, state, self.library.system_dir()) {
            Ok(player) => self.player = Some(player),
            Err(e) => self.toast(e, true),
        }
    }

    fn quit_game(&mut self) {
        let Some(player) = self.player.take() else {
            return;
        };
        let game = player.game.clone();
        let emulator = player.emulator.clone();
        let seconds = player.close();
        let _ = self.library.mark_played(game.clone(), seconds);
        if let Some(client) = self.client(&game) {
            self.jobs.after_play(client, game, emulator);
        }
    }

    fn play(&mut self, game: &Game) {
        let Some(client) = self.client(game) else {
            self.toast("Server fehlt", true);
            return;
        };
        let preferred = self.preferred.get(&game.platform_slug).cloned();
        self.jobs.prepare(client, game.clone(), preferred);
    }

    fn open_detail(&mut self, game: Game) {
        if let Some(client) = self.client(&game) {
            self.jobs.load_detail(client, game.clone());
        }
        self.stack.push(Screen::Detail(game));
    }

    fn view_key(&self) -> String {
        match self.stack.last() {
            Some(Screen::Platform(p)) => format!("platform|{}", p.id),
            Some(Screen::Detail(g)) => format!("detail|{}", g.id),
            None => format!("{:?}", self.tab),
        }
    }

    // ---- Rows of the current view ----

    fn grid(&self, games: &[Game]) -> Vec<Row> {
        games
            .chunks(self.columns.max(1))
            .map(|chunk| Row {
                title: None,
                items: chunk.iter().cloned().map(Item::Game).collect(),
            })
            .collect()
    }

    fn rows(&self) -> Vec<Row> {
        match self.stack.last() {
            Some(Screen::Platform(p)) => {
                let games = self
                    .platform_games
                    .get(&p.id)
                    .map(|g| g.games.clone())
                    .unwrap_or_default();
                self.grid(&games)
            }
            Some(Screen::Detail(game)) => self.detail_rows(game),
            None => match self.tab {
                Tab::Home => {
                    let mut rows = Vec::new();
                    let ids: Vec<String> = self.clients.keys().cloned().collect();
                    let recent: Vec<Item> = self
                        .library
                        .continue_playing(ids)
                        .into_iter()
                        .map(|e| Item::Game(e.game))
                        .collect();
                    if !recent.is_empty() {
                        rows.push(Row {
                            title: Some("Weiterspielen".into()),
                            items: recent,
                        });
                    }
                    let mut servers: Vec<_> = self.shelves.iter().collect();
                    servers.sort_by_key(|(id, _)| id.to_string());
                    for (id, shelves) in servers {
                        let name = self
                            .clients
                            .get(id)
                            .map(|c| c.server().name)
                            .unwrap_or_default();
                        for shelf in shelves.iter().filter(|s| !s.games.is_empty()) {
                            let title = if self.clients.len() > 1 {
                                format!("{} · {name}", shelf.title)
                            } else {
                                shelf.title.clone()
                            };
                            rows.push(Row {
                                title: Some(title),
                                items: shelf.games.iter().cloned().map(Item::Game).collect(),
                            });
                        }
                    }
                    rows
                }
                Tab::Library => {
                    let games: Vec<Game> =
                        self.library.entries().into_iter().map(|e| e.game).collect();
                    self.grid(&games)
                }
                Tab::Platforms => {
                    let mut all: Vec<Platform> = self
                        .platforms
                        .values()
                        .flatten()
                        .filter(|p| p.game_count > 0)
                        .cloned()
                        .collect();
                    all.sort_by_key(|p| p.name.to_lowercase());
                    let per_row = (self.columns / 2).max(1);
                    all.chunks(per_row)
                        .map(|c| Row {
                            title: None,
                            items: c.iter().cloned().map(Item::Platform).collect(),
                        })
                        .collect()
                }
                Tab::Search => {
                    let mut rows = vec![Row {
                        title: None,
                        items: vec![Item::Button(Action::Search, "Suchen".into())],
                    }];
                    rows.extend(self.grid(&self.results));
                    rows
                }
                Tab::Settings => self.settings_rows(),
            },
        }
    }

    fn detail_rows(&self, game: &Game) -> Vec<Row> {
        let mut actions = vec![Item::Button(Action::Play, "▶  Spielen".into())];
        if self.library.is_downloaded(game.clone()) {
            actions.push(Item::Button(
                Action::DeleteDownload,
                "Download löschen".into(),
            ));
        } else {
            actions.push(Item::Button(Action::Download, "Laden".into()));
        }
        actions.push(Item::Button(Action::Back, "Zurück".into()));
        let mut rows = vec![Row {
            title: None,
            items: actions,
        }];
        let current = self.preferred.get(&game.platform_slug);
        let mut choices: Vec<Item> = usable_cores(&game.platform_slug)
            .into_iter()
            .map(|c| {
                let mark = if current == Some(&c.name) { "✓ " } else { "" };
                let installed = if installed_core(&self.data, &c.name).is_some() {
                    ""
                } else {
                    " ↓"
                };
                Item::Button(
                    Action::Emulator(c.name.clone()),
                    format!("{mark}{}{installed}", c.display_name),
                )
            })
            .collect();
        if let Some(system) = game
            .system
            .or_else(|| native_system_for_file(game.file_name.clone()))
        {
            let native = Emulator::Native { system };
            let mark = if current.map(String::as_str) == Some(system.emulator_tag()) {
                "✓ "
            } else {
                ""
            };
            choices.push(Item::Button(
                Action::Emulator(native.tag()),
                format!("{mark}{}", native.display()),
            ));
        }
        if !choices.is_empty() {
            rows.push(Row {
                title: Some("Emulator".into()),
                items: choices,
            });
        }
        rows
    }

    fn settings_rows(&self) -> Vec<Row> {
        let mut rows = Vec::new();
        let servers: Vec<Item> = self
            .servers
            .servers()
            .into_iter()
            .map(|s| {
                Item::Button(
                    Action::RemoveServer(s.id.clone()),
                    format!("{} entfernen", s.name),
                )
            })
            .collect();
        if !servers.is_empty() {
            rows.push(Row {
                title: Some("Server".into()),
                items: servers,
            });
        }
        rows.push(Row {
            title: Some("Server hinzufügen".into()),
            items: vec![Item::Button(Action::SaveServer, "Verbinden".into())],
        });
        let count = CoreTarget::current()
            .map(|t| cores_for_device(t, PerformanceTier::Heavy).len())
            .unwrap_or(0);
        rows.push(Row {
            title: Some("RetroArch-Cores".into()),
            items: vec![
                Item::Button(Action::LoadCores, format!("Alle {count} Cores laden")),
                Item::Button(Action::Refresh, "Bibliothek neu laden".into()),
                Item::Button(Action::Quit, "GameShelf beenden".into()),
            ],
        });
        rows
    }

    // ---- Navigation ----

    fn navigate(&mut self, rows: &[Row], events: &[Nav]) -> Option<Item> {
        let key = self.view_key();
        let mut sel = self.selections.get(&key).copied().unwrap_or_default();
        let mut activated = None;
        for nav in events {
            if rows.is_empty() {
                break;
            }
            sel.row = sel.row.min(rows.len() - 1);
            let len = rows[sel.row].items.len().max(1);
            match nav {
                Nav::Up if sel.row > 0 => sel.row -= 1,
                Nav::Down if sel.row + 1 < rows.len() => sel.row += 1,
                Nav::Left if sel.col > 0 => sel.col = sel.col.min(len - 1) - 1,
                Nav::Right if sel.col + 1 < len => sel.col += 1,
                Nav::Accept => {
                    activated = rows[sel.row].items.get(sel.col.min(len - 1)).cloned();
                }
                _ => {}
            }
            self.moved = true;
        }
        if !rows.is_empty() {
            sel.row = sel.row.min(rows.len() - 1);
        }
        self.selections.insert(key, sel);
        activated
    }

    fn activate(&mut self, item: Item) {
        match item {
            Item::Game(game) => self.open_detail(game),
            Item::Platform(platform) => {
                if !self.platform_games.contains_key(&platform.id)
                    && let Some(client) = self.clients.get(&platform.server_id)
                {
                    self.platform_games.insert(
                        platform.id.clone(),
                        PlatformGames {
                            games: Vec::new(),
                            total: 0,
                            loading: true,
                        },
                    );
                    self.jobs.load_games(client.clone(), platform.clone(), 0);
                }
                self.stack.push(Screen::Platform(platform));
            }
            Item::Button(action, _) => self.run(action),
        }
    }

    fn current_game(&self) -> Option<Game> {
        match self.stack.last() {
            Some(Screen::Detail(game)) => Some(game.clone()),
            _ => None,
        }
    }

    fn run(&mut self, action: Action) {
        match action {
            Action::Play => {
                if let Some(game) = self.current_game() {
                    self.play(&game);
                }
            }
            Action::Download => {
                if let Some(game) = self.current_game()
                    && let Some(client) = self.client(&game)
                {
                    self.jobs.download(client, game);
                }
            }
            Action::DeleteDownload => {
                if let Some(game) = self.current_game() {
                    let _ = self.library.remove_download(game);
                    self.toast("Download gelöscht, Spielstände bleiben", false);
                }
            }
            Action::Back => {
                self.stack.pop();
            }
            Action::Emulator(tag) => {
                if let Some(game) = self.current_game() {
                    self.preferred.insert(game.platform_slug, tag);
                    self.write_json("emulators.json", &self.preferred);
                }
            }
            Action::SaveServer => {
                let e = &self.editor;
                if e.url.trim().is_empty() {
                    self.toast("Adresse fehlt", true);
                    return;
                }
                let url = normalize_server_url(e.url.trim().to_string());
                let name = if e.name.trim().is_empty() {
                    "RomM".to_string()
                } else {
                    e.name.trim().to_string()
                };
                let server = ServerConfig {
                    id: self.servers.new_id(),
                    kind: ServerKind::Romm,
                    name,
                    url,
                    user: e.user.trim().to_string(),
                };
                self.jobs.save_server(server, e.secret.clone());
            }
            Action::RemoveServer(id) => {
                let _ = self.servers.remove(id.clone());
                let _ = self.library.remove_server(id.clone());
                self.clients.remove(&id);
                self.shelves.remove(&id);
                self.platforms.remove(&id);
                self.secrets.remove(&id);
                self.write_json("secrets.json", &self.secrets);
            }
            Action::LoadCores => {
                if let Some(target) = CoreTarget::current() {
                    let names = cores_for_device(target, PerformanceTier::Heavy)
                        .into_iter()
                        .map(|c| c.name)
                        .filter(|n| installed_core(&self.data, n).is_none())
                        .collect();
                    self.jobs.download_cores(names);
                }
            }
            Action::Search => {
                let query = self.query.trim().to_string();
                if !query.is_empty() {
                    self.jobs
                        .search(self.clients.values().cloned().collect(), query);
                }
            }
            Action::Refresh => self.refresh(),
            Action::Quit => std::process::exit(0),
        }
    }

    // ---- Drawing ----

    fn cover(&mut self, ui: &mut egui::Ui, game: &Game, rect: egui::Rect) {
        let painter = ui.painter_at(rect);
        let radius = CornerRadius::same(10);
        let texture = game.cover_url.as_ref().and_then(|url| {
            if !self.requested.contains(url) {
                self.requested.insert(url.clone());
                self.jobs.cover(url.clone(), self.headers(&game.server_id));
            }
            self.covers.get(url).cloned().flatten()
        });
        match texture {
            Some(t) => {
                // Fill the card, cropping the cover like iOS' aspect-fill.
                let [w, h] = t.resolution();
                let image_aspect = w as f32 / h as f32;
                let rect_aspect = rect.width() / rect.height();
                let uv = if image_aspect > rect_aspect {
                    let crop = (1.0 - rect_aspect / image_aspect) / 2.0;
                    egui::Rect::from_min_max(egui::pos2(crop, 0.0), egui::pos2(1.0 - crop, 1.0))
                } else {
                    let crop = (1.0 - image_aspect / rect_aspect) / 2.0;
                    egui::Rect::from_min_max(egui::pos2(0.0, crop), egui::pos2(1.0, 1.0 - crop))
                };
                egui::Image::new(&t)
                    .uv(uv)
                    .corner_radius(radius)
                    .paint_at(ui, rect);
            }
            None => {
                painter.rect_filled(rect, radius, Color32::from_rgb(52, 40, 92));
                painter.text(
                    rect.center(),
                    egui::Align2::CENTER_CENTER,
                    game.title.chars().next().unwrap_or('?').to_string(),
                    FontId::proportional(56.0),
                    Color32::from_white_alpha(140),
                );
            }
        }
    }

    fn draw_item(&mut self, ui: &mut egui::Ui, item: &Item, selected: bool) -> egui::Response {
        match item {
            Item::Game(game) => {
                let (rect, response) = ui.allocate_exact_size(CARD, Sense::click());
                let cover = egui::Rect::from_min_size(rect.min, Vec2::new(CARD.x, COVER_H));
                self.cover(ui, game, cover);
                if self.library.is_downloaded(game.clone()) {
                    let badge = egui::Rect::from_min_size(
                        cover.right_top() + Vec2::new(-34.0, 8.0),
                        Vec2::splat(26.0),
                    );
                    ui.painter().circle_filled(badge.center(), 13.0, ACCENT);
                    ui.painter().text(
                        badge.center(),
                        egui::Align2::CENTER_CENTER,
                        "✓",
                        FontId::proportional(16.0),
                        Color32::BLACK,
                    );
                }
                if selected || response.hovered() {
                    ui.painter().rect_stroke(
                        cover.expand(3.0),
                        CornerRadius::same(12),
                        Stroke::new(3.0, ACCENT),
                        egui::StrokeKind::Outside,
                    );
                }
                let text =
                    egui::Rect::from_min_max(egui::pos2(rect.min.x, cover.max.y + 6.0), rect.max);
                let galley = ui.painter().layout(
                    game.title.clone(),
                    FontId::proportional(16.0),
                    if selected {
                        Color32::WHITE
                    } else {
                        Color32::from_gray(200)
                    },
                    CARD.x,
                );
                ui.painter_at(text).galley(text.min, galley, Color32::WHITE);
                response
            }
            Item::Platform(platform) => {
                let size = Vec2::new(CARD.x * 2.0 + GAP, 96.0);
                let (rect, response) = ui.allocate_exact_size(size, Sense::click());
                let fill = if selected {
                    ACCENT.gamma_multiply(0.35)
                } else {
                    Color32::from_gray(38)
                };
                ui.painter().rect_filled(rect, CornerRadius::same(14), fill);
                if selected || response.hovered() {
                    ui.painter().rect_stroke(
                        rect,
                        CornerRadius::same(14),
                        Stroke::new(3.0, ACCENT),
                        egui::StrokeKind::Inside,
                    );
                }
                ui.painter().text(
                    rect.left_center() + Vec2::new(20.0, -12.0),
                    egui::Align2::LEFT_CENTER,
                    &platform.name,
                    FontId::proportional(20.0),
                    Color32::WHITE,
                );
                let emulators =
                    usable_cores(&platform.slug).len() + usize::from(platform.system.is_some());
                let note = if emulators == 0 {
                    " · kein Emulator"
                } else {
                    ""
                };
                ui.painter().text(
                    rect.left_center() + Vec2::new(20.0, 16.0),
                    egui::Align2::LEFT_CENTER,
                    format!("{} Spiele{note}", platform.game_count),
                    FontId::proportional(15.0),
                    Color32::from_gray(170),
                );
                response
            }
            Item::Button(_, label) => {
                let text = RichText::new(label).size(18.0);
                let mut button = egui::Button::new(text)
                    .min_size(Vec2::new(150.0, 48.0))
                    .corner_radius(CornerRadius::same(24));
                if selected {
                    button = button
                        .fill(ACCENT.gamma_multiply(0.45))
                        .stroke(Stroke::new(2.0, ACCENT));
                }
                ui.add(button)
            }
        }
    }

    fn draw_rows(&mut self, ui: &mut egui::Ui, rows: &[Row]) -> Option<Item> {
        let key = self.view_key();
        let sel = self.selections.get(&key).copied().unwrap_or_default();
        let mut clicked = None;
        for (r, row) in rows.iter().enumerate() {
            if let Some(title) = &row.title {
                ui.add_space(8.0);
                ui.label(RichText::new(title).size(22.0).strong());
                ui.add_space(4.0);
            }
            let mut horizontal = |ui: &mut egui::Ui, app: &mut App| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = GAP;
                    for (c, item) in row.items.iter().enumerate() {
                        let selected = r == sel.row && c == sel.col.min(row.items.len() - 1);
                        let response = app.draw_item(ui, item, selected);
                        if selected && app.moved {
                            response.scroll_to_me(Some(Align::Center));
                        }
                        if response.clicked() {
                            app.selections
                                .insert(key.clone(), Selection { row: r, col: c });
                            clicked = Some(item.clone());
                        }
                    }
                });
            };
            let cards = matches!(row.items.first(), Some(Item::Game(_)));
            if row.title.is_some() && cards {
                // Shelves scroll sideways, like the iOS app's rows.
                egui::ScrollArea::horizontal()
                    .id_salt(("row", r, &key))
                    .show(ui, |ui| horizontal(ui, self));
            } else {
                horizontal(ui, self);
            }
            ui.add_space(GAP / 2.0);
        }
        self.moved = false;
        clicked
    }

    fn header(&self, ui: &mut egui::Ui, title: &str) {
        ui.label(RichText::new(title).size(34.0).strong());
        ui.add_space(6.0);
    }

    fn view(&mut self, ui: &mut egui::Ui, events: &[Nav]) {
        self.columns = (((ui.available_width() + GAP) / (CARD.x + GAP)) as usize).max(1);
        let rows = self.rows();
        let mut activated = self.navigate(&rows, events);

        // Load more games when the selection nears the end of a platform list.
        if let Some(Screen::Platform(p)) = self.stack.last().cloned() {
            let sel = self
                .selections
                .get(&self.view_key())
                .copied()
                .unwrap_or_default();
            if let Some(pg) = self.platform_games.get_mut(&p.id)
                && !pg.loading
                && (pg.games.len() as u32) < pg.total
                && sel.row + 3 >= rows.len()
                && let Some(client) = self.clients.get(&p.server_id)
            {
                pg.loading = true;
                self.jobs
                    .load_games(client.clone(), p.clone(), pg.games.len() as u32);
            }
        }

        egui::ScrollArea::vertical()
            .id_salt(self.view_key())
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.add_space(8.0);
                match self.stack.last().cloned() {
                    Some(Screen::Platform(p)) => {
                        self.header(ui, &p.name);
                        if rows.is_empty() {
                            ui.label("Lade …");
                        }
                    }
                    Some(Screen::Detail(game)) => self.detail_header(ui, &game),
                    None => self.tab_header(ui),
                }
                if let Some(item) = self.draw_rows(ui, &rows) {
                    activated = Some(item);
                }
                if let Some(Screen::Detail(game)) = self.stack.last().cloned() {
                    self.detail_body(ui, &game);
                }
                if self.stack.is_empty() && self.tab == Tab::Settings {
                    self.settings_body(ui);
                }
                ui.add_space(40.0);
            });
        if let Some(item) = activated {
            self.activate(item);
        }
    }

    fn tab_header(&mut self, ui: &mut egui::Ui) {
        match self.tab {
            Tab::Home => {
                self.header(ui, "Jetzt spielen");
                if self.clients.is_empty() {
                    ui.label("Verbinde unter Einstellungen deinen RomM-Server.");
                }
                for user in self.users.values() {
                    let ra = user
                        .ra_user
                        .as_ref()
                        .map(|r| format!(" · RetroAchievements: {r}"))
                        .unwrap_or_default();
                    ui.label(
                        RichText::new(format!(
                            "{} · {} Erfolge in {} Spielen{ra}",
                            user.name, user.achievements_earned, user.games_with_achievements
                        ))
                        .color(Color32::from_gray(170)),
                    );
                }
            }
            Tab::Library => {
                self.header(ui, "Bibliothek");
                if self.library.entries().is_empty() {
                    ui.label("Geladene und gespielte Spiele erscheinen hier.");
                }
            }
            Tab::Platforms => self.header(ui, "Plattformen"),
            Tab::Search => {
                self.header(ui, "Suche");
                let response = ui.add(
                    egui::TextEdit::singleline(&mut self.query)
                        .hint_text("Titel suchen")
                        .font(FontId::proportional(20.0))
                        .desired_width(480.0),
                );
                if response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    self.run(Action::Search);
                }
                if let Some(q) = &self.searched
                    && self.results.is_empty()
                {
                    ui.label(format!("Nichts gefunden für „{q}“."));
                }
                ui.add_space(8.0);
            }
            Tab::Settings => {
                self.header(ui, "Einstellungen");
                ui.label(RichText::new("Neuer RomM-Server").size(18.0));
                egui::Grid::new("editor")
                    .num_columns(2)
                    .spacing([12.0, 8.0])
                    .show(ui, |ui| {
                        let field =
                            |ui: &mut egui::Ui, label: &str, value: &mut String, password: bool| {
                                ui.label(label);
                                ui.add(
                                    egui::TextEdit::singleline(value)
                                        .password(password)
                                        .font(FontId::proportional(18.0))
                                        .desired_width(420.0),
                                );
                                ui.end_row();
                            };
                        field(ui, "Name", &mut self.editor.name, false);
                        field(ui, "Adresse", &mut self.editor.url, false);
                        field(ui, "Benutzer", &mut self.editor.user, false);
                        field(ui, "Passwort / Token", &mut self.editor.secret, true);
                    });
                ui.label(
                    RichText::new("Ohne Benutzer gilt das Feld als API-Token. Bildschirmtastatur auf dem Steam Deck: Steam + X.")
                        .color(Color32::from_gray(150)),
                );
            }
        }
    }

    fn settings_body(&mut self, ui: &mut egui::Ui) {
        ui.add_space(12.0);
        ui.label(RichText::new("Installierte Cores").size(20.0).strong());
        let target = CoreTarget::current();
        let all = target
            .map(|t| cores_for_device(t, PerformanceTier::Heavy))
            .unwrap_or_default();
        for core in &all {
            let installed = installed_core(&self.data, &core.name).is_some();
            let nc = if core.non_commercial {
                " · nur nichtkommerziell"
            } else {
                ""
            };
            ui.label(format!(
                "{} {}  ({}){nc}",
                if installed { "✓" } else { "·" },
                core.display_name,
                core.platforms.first().cloned().unwrap_or_default()
            ));
        }
        if target.is_none() {
            ui.label("Für dieses System bietet der libretro-Buildbot keine Cores an.");
        }
        ui.add_space(12.0);
        ui.label(RichText::new("Controller").size(20.0).strong());
        let pads = self.input.controllers();
        if pads.is_empty() {
            ui.label("Kein Controller verbunden. Tastatur: Pfeile, Enter, Esc, Q/E für Tabs.");
        }
        for pad in pads {
            ui.label(format!("🎮 {pad}"));
        }
        ui.label(
            RichText::new("Im Menü: Steuerkreuz, A wählt, B zurück, L/R wechselt den Tab. Im Spiel: Guide oder Select + Start pausiert.")
                .color(Color32::from_gray(150)),
        );
        ui.add_space(12.0);
        ui.label(RichText::new("Speicherort").size(20.0).strong());
        ui.label(self.data.to_string_lossy());
        ui.label(format!(
            "Downloads: {:.1} MB · BIOS-Dateien in {}",
            self.library.downloads_size() as f64 / 1_048_576.0,
            self.library.system_dir()
        ));
        ui.label(format!("GameShelf {}", env!("CARGO_PKG_VERSION")));
    }

    fn detail_header(&mut self, ui: &mut egui::Ui, game: &Game) {
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(Vec2::new(200.0, 266.0), Sense::hover());
            self.cover(ui, game, rect);
            ui.add_space(16.0);
            ui.vertical(|ui| {
                ui.label(RichText::new(&game.title).size(32.0).strong());
                let year = game.year.map(|y| format!(" · {y}")).unwrap_or_default();
                ui.label(
                    RichText::new(format!(
                        "{}{year} · {:.1} MB",
                        game.platform_name,
                        game.size_bytes as f64 / 1_048_576.0
                    ))
                    .color(Color32::from_gray(170)),
                );
                if let Some(summary) = self
                    .details
                    .get(&game.id)
                    .and_then(|d| d.game.summary.clone())
                    .or_else(|| game.summary.clone())
                {
                    ui.add_space(8.0);
                    ui.add(egui::Label::new(RichText::new(summary).size(16.0)).wrap());
                }
            });
        });
        ui.add_space(12.0);
    }

    fn detail_body(&mut self, ui: &mut egui::Ui, game: &Game) {
        let Some(detail) = self.details.get(&game.id).cloned() else {
            ui.label("Lade Details …");
            return;
        };
        if !detail.saves.is_empty() || !detail.states.is_empty() {
            ui.label(
                RichText::new("Spielstände auf dem Server")
                    .size(22.0)
                    .strong(),
            );
            for save in detail.saves.iter().chain(detail.states.iter()) {
                ui.label(format!(
                    "{}  · {} · {:.0} KB",
                    save.file_name,
                    save.emulator.clone().unwrap_or_else(|| "?".into()),
                    save.size_bytes as f64 / 1024.0
                ));
            }
            ui.add_space(10.0);
        }
        if !detail.achievements.is_empty() {
            let earned = detail.achievements.iter().filter(|a| a.earned).count();
            ui.label(
                RichText::new(format!(
                    "Erfolge · {earned} von {}",
                    detail.achievements.len()
                ))
                .size(22.0)
                .strong(),
            );
            for a in &detail.achievements {
                let url = if a.earned {
                    a.badge_url.clone()
                } else {
                    a.badge_locked_url.clone().or(a.badge_url.clone())
                };
                ui.horizontal(|ui| {
                    let (rect, _) = ui.allocate_exact_size(Vec2::splat(48.0), Sense::hover());
                    if let Some(url) = url {
                        if !self.requested.contains(&url) {
                            self.requested.insert(url.clone());
                            self.jobs.cover(url.clone(), self.headers(&game.server_id));
                        }
                        if let Some(Some(t)) = self.covers.get(&url) {
                            egui::Image::new(t)
                                .corner_radius(CornerRadius::same(6))
                                .paint_at(ui, rect);
                        }
                    }
                    ui.vertical(|ui| {
                        let mark = if a.earned_hardcore {
                            "🏆 "
                        } else if a.earned {
                            "✓ "
                        } else {
                            ""
                        };
                        ui.label(
                            RichText::new(format!("{mark}{} · {} P", a.title, a.points)).size(17.0),
                        );
                        ui.label(RichText::new(&a.description).color(Color32::from_gray(160)));
                    });
                });
            }
        }
    }

    fn tabs(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.add_space(12.0);
            ui.label(
                RichText::new("L1")
                    .size(13.0)
                    .color(Color32::from_gray(120)),
            );
            for (tab, label) in TABS {
                let selected = self.tab == tab && self.stack.is_empty();
                let text = RichText::new(label).size(18.0);
                let text = if selected {
                    text.color(Color32::BLACK)
                } else {
                    text
                };
                let mut button = egui::Button::new(text)
                    .corner_radius(CornerRadius::same(18))
                    .min_size(Vec2::new(0.0, 36.0));
                button = if selected {
                    button.fill(ACCENT)
                } else {
                    button.fill(Color32::TRANSPARENT)
                };
                if ui.add(button).clicked() {
                    self.tab = tab;
                    self.stack.clear();
                }
            }
            ui.label(
                RichText::new("R1")
                    .size(13.0)
                    .color(Color32::from_gray(120)),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(12.0);
                if let Some(busy) = &self.busy {
                    ui.label(busy);
                    ui.spinner();
                }
            });
        });
    }

    fn switch_tab(&mut self, delta: isize) {
        let index = TABS.iter().position(|(t, _)| *t == self.tab).unwrap_or(0) as isize;
        let next = (index + delta).rem_euclid(TABS.len() as isize) as usize;
        self.tab = TABS[next].0;
        self.stack.clear();
        self.moved = true;
    }

    fn conflict_dialog(&mut self, ctx: &egui::Context, events: &[Nav]) {
        let Some((game, emulator, remote, mut choice)) = self.conflict.clone() else {
            return;
        };
        let mut decided = None;
        for nav in events {
            match nav {
                Nav::Left | Nav::Up => choice = 0,
                Nav::Right | Nav::Down => choice = 1,
                Nav::Accept => decided = Some(choice == 0),
                _ => {}
            }
        }
        egui::Window::new("Zwei Spielstände")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.label(format!(
                    "„{}“ wurde hier und auf dem Server weitergespielt. Welcher Stand soll gelten? Der andere bleibt auf dem Server erhalten.",
                    game.title
                ));
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    for (i, label) in ["Server-Stand laden", "Diesen behalten"].iter().enumerate() {
                        let mut b = egui::Button::new(RichText::new(*label).size(18.0))
                            .min_size(Vec2::new(200.0, 46.0));
                        if choice == i {
                            b = b.fill(ACCENT.gamma_multiply(0.45)).stroke(Stroke::new(2.0, ACCENT));
                        }
                        if ui.add(b).clicked() {
                            decided = Some(i == 0);
                        }
                    }
                });
            });
        if let Some(use_server) = decided {
            self.conflict = None;
            if let Some(client) = self.client(&game) {
                self.jobs
                    .resolve_conflict(client, game, emulator, remote, use_server);
            }
        } else {
            self.conflict = Some((game, emulator, remote, choice));
        }
    }

    fn player_view(&mut self, root: &mut egui::Ui) {
        let ctx = &root.ctx().clone();
        let (buttons, pause) = self.input.game(ctx);
        let mut quit = false;
        let mut upload_state = false;
        if let Some(player) = &mut self.player {
            if pause {
                let paused = !player.paused;
                player.set_paused(paused);
                player.menu_selection = 0;
            }
            let menu_events = if player.paused {
                self.input.menu(ctx)
            } else {
                Vec::new()
            };
            player.step(ctx, if player.paused { 0 } else { buttons });
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE.fill(Color32::BLACK))
                .show(root, |ui| player.draw(ui));
            if player.paused {
                const ITEMS: [&str; 5] = [
                    "Weiterspielen",
                    "Zustand speichern",
                    "Zustand laden",
                    "Neu starten",
                    "Spiel beenden",
                ];
                let mut chosen = None;
                for nav in &menu_events {
                    match nav {
                        Nav::Up => player.menu_selection = player.menu_selection.saturating_sub(1),
                        Nav::Down => {
                            player.menu_selection = (player.menu_selection + 1).min(ITEMS.len() - 1)
                        }
                        Nav::Accept => chosen = Some(player.menu_selection),
                        Nav::Back | Nav::Pause => chosen = Some(0),
                        _ => {}
                    }
                }
                egui::Window::new(player.game.title.clone())
                    .collapsible(false)
                    .resizable(false)
                    .title_bar(true)
                    .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                    .show(ctx, |ui| {
                        ui.label(
                            RichText::new(player.emulator.display()).color(Color32::from_gray(160)),
                        );
                        ui.add_space(6.0);
                        for (i, label) in ITEMS.iter().enumerate() {
                            let mut b = egui::Button::new(RichText::new(*label).size(20.0))
                                .min_size(Vec2::new(280.0, 46.0));
                            if player.menu_selection == i {
                                b = b
                                    .fill(ACCENT.gamma_multiply(0.45))
                                    .stroke(Stroke::new(2.0, ACCENT));
                            }
                            if ui.add(b).clicked() {
                                chosen = Some(i);
                            }
                        }
                    });
                match chosen {
                    Some(0) => player.set_paused(false),
                    Some(1) => match player.save_state() {
                        Ok(()) => {
                            upload_state = true;
                            player.set_paused(false);
                        }
                        Err(e) => player.notice = Some((e, Instant::now())),
                    },
                    Some(2) => match player.load_state() {
                        Ok(()) => player.set_paused(false),
                        Err(e) => player.notice = Some((e, Instant::now())),
                    },
                    Some(3) => {
                        player.reset();
                        player.set_paused(false);
                    }
                    Some(4) => quit = true,
                    _ => {}
                }
            }
            if let Some((text, since)) = &player.notice {
                if since.elapsed() < Duration::from_secs(4) {
                    egui::Area::new(egui::Id::unique("notice"))
                        .anchor(egui::Align2::CENTER_BOTTOM, Vec2::new(0.0, -30.0))
                        .show(ctx, |ui| {
                            egui::Frame::popup(ui.style()).show(ui, |ui| ui.label(text));
                        });
                } else {
                    player.notice = None;
                }
            }
            ctx.request_repaint();
        }
        if upload_state
            && let Some(player) = &self.player
            && let Some(client) = self.client(&player.game)
        {
            let key = format!("{}|{}", player.game.id, player.emulator.tag());
            let previous = self.states.lock().unwrap().get(&key).cloned();
            self.jobs.upload_state(
                client,
                player.game.clone(),
                player.emulator.clone(),
                player.state_path.clone(),
                previous,
                self.states.clone(),
            );
        }
        if quit {
            self.quit_game();
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = &ui.ctx().clone();
        self.handle(ctx);
        if self.player.is_some() {
            self.player_view(ui);
            return;
        }
        let events = self.input.menu(ctx);
        let mut view_events = Vec::new();
        if self.conflict.is_some() {
            self.conflict_dialog(ctx, &events);
        } else {
            for nav in &events {
                match nav {
                    Nav::Prev => self.switch_tab(-1),
                    Nav::Next => self.switch_tab(1),
                    Nav::Back => {
                        self.stack.pop();
                    }
                    Nav::Action => {
                        if let Some(game) = self.current_game() {
                            self.play(&game);
                        }
                    }
                    other => view_events.push(*other),
                }
            }
        }
        egui::Panel::top("tabs")
            .frame(
                egui::Frame::NONE
                    .fill(Color32::from_gray(18))
                    .inner_margin(10.0),
            )
            .show(ui, |ui| self.tabs(ui));
        if !self.toasts.is_empty() {
            egui::Panel::bottom("toasts")
                .frame(
                    egui::Frame::NONE
                        .fill(Color32::from_gray(24))
                        .inner_margin(10.0),
                )
                .show(ui, |ui| {
                    for toast in &self.toasts {
                        let color = if toast.error {
                            Color32::from_rgb(255, 140, 140)
                        } else {
                            Color32::from_gray(220)
                        };
                        ui.label(RichText::new(&toast.text).color(color).size(16.0));
                    }
                });
        }
        egui::CentralPanel::default()
            .frame(
                egui::Frame::NONE
                    .fill(Color32::from_gray(10))
                    .inner_margin(egui::Margin::symmetric(28, 8)),
            )
            .show(ui, |ui| self.view(ui, &view_events));
        if self.input.active() {
            ctx.request_repaint_after(Duration::from_millis(16));
        }
    }
}

fn style(ctx: &egui::Context) {
    ctx.set_visuals(egui::Visuals::dark());
    ctx.global_style_mut(|style| {
        use egui::TextStyle;
        style
            .text_styles
            .insert(TextStyle::Body, FontId::proportional(17.0));
        style
            .text_styles
            .insert(TextStyle::Button, FontId::proportional(17.0));
        style
            .text_styles
            .insert(TextStyle::Heading, FontId::proportional(28.0));
        style.spacing.item_spacing = Vec2::new(10.0, 8.0);
        style.spacing.button_padding = Vec2::new(16.0, 8.0);
        style.visuals.selection.bg_fill = ACCENT.gamma_multiply(0.6);
        style.visuals.hyperlink_color = ACCENT;
    });
}
