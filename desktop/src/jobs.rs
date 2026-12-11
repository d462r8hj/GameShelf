//! Work off the UI thread: server requests, ROM and core downloads, save sync
//! and covers. Each job runs on its own thread and reports back as a [`Msg`].

use std::collections::HashMap;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};

use eframe::egui;
use gameshelf_core::{
    CoreDescriptor, CoreTarget, Game, GameDetail, GameLibrary, GamePage, HttpHeader,
    NativeTransport, PerformanceTier, Platform, RemoteSave, SaveKind, SaveSyncAction, ServerClient,
    ServerConfig, Shelf, SyncRecord, System, UserInfo, core_download_url, core_file_name,
    cores_for_platform, native_system_for_file, plan_save_sync, save_file_hash,
};

/// One way to play a game.
#[derive(Debug, Clone, PartialEq)]
pub enum Emulator {
    Native {
        system: System,
    },
    Core {
        name: String,
        display: String,
        path: String,
    },
}

impl Emulator {
    /// The tag stored with saves, the same as the iOS app uses.
    pub fn tag(&self) -> String {
        match self {
            Emulator::Native { system } => system.emulator_tag().to_string(),
            Emulator::Core { name, .. } => name.clone(),
        }
    }

    pub fn display(&self) -> String {
        match self {
            Emulator::Native {
                system: System::Nes,
            } => "TetaNES (eingebaut)".into(),
            Emulator::Native { .. } => "Mizu (eingebaut)".into(),
            Emulator::Core { display, .. } => display.clone(),
        }
    }
}

/// A cover or badge to fetch, with the server's auth headers.
type CoverRequest = (String, Vec<HttpHeader>);

pub enum Msg {
    Status(String),
    Error(String),
    Busy(Option<String>),
    ServerSaved(ServerConfig, String),
    Shelves(String, Vec<Shelf>),
    User(String, UserInfo),
    Platforms(String, Vec<Platform>),
    Games(String, GamePage),
    Search(String, Vec<Game>),
    Detail(Box<GameDetail>),
    Cover(String, Option<egui::ColorImage>),
    Conflict(Game, Emulator, RemoteSave),
    Ready(Game, Emulator),
    CoresChanged,
}

#[derive(Clone)]
pub struct Jobs {
    tx: Sender<Msg>,
    ctx: egui::Context,
    pub transport: Arc<NativeTransport>,
    pub library: Arc<GameLibrary>,
    pub data: PathBuf,
    covers_queue: Arc<Mutex<Vec<CoverRequest>>>,
}

pub fn cores_dir(data: &Path) -> PathBuf {
    data.join("cores")
}

/// The core's library in the data folder, if it was downloaded.
pub fn installed_core(data: &Path, name: &str) -> Option<PathBuf> {
    let target = CoreTarget::current()?;
    let path = cores_dir(data).join(core_file_name(name.into(), target));
    path.exists().then_some(path)
}

/// Cores this device can run: no hardware rendering yet, so up to `Heavy`.
pub fn usable_cores(slug: &str) -> Vec<CoreDescriptor> {
    cores_for_platform(slug.into())
        .into_iter()
        .filter(|c| c.tier <= PerformanceTier::Heavy)
        .collect()
}

impl Jobs {
    pub fn new(
        ctx: egui::Context,
        library: Arc<GameLibrary>,
        data: PathBuf,
    ) -> (Jobs, Receiver<Msg>) {
        let (tx, rx) = channel();
        let jobs = Jobs {
            tx,
            ctx,
            transport: Arc::new(NativeTransport::new()),
            library,
            data,
            covers_queue: Arc::new(Mutex::new(Vec::new())),
        };
        for _ in 0..4 {
            let worker = jobs.clone();
            std::thread::spawn(move || worker.cover_worker());
        }
        (jobs, rx)
    }

    pub fn send(&self, msg: Msg) {
        let _ = self.tx.send(msg);
        self.ctx.request_repaint();
    }

    fn spawn(&self, work: impl FnOnce(&Jobs) + Send + 'static) {
        let jobs = self.clone();
        std::thread::spawn(move || work(&jobs));
    }

    pub fn client(&self, server: ServerConfig, secret: String) -> Arc<ServerClient> {
        ServerClient::new(server, secret, self.transport.clone())
    }

    pub fn save_server(&self, server: ServerConfig, secret: String) {
        self.spawn(move |jobs| {
            jobs.send(Msg::Busy(Some("Verbinde …".into())));
            let client = jobs.client(server.clone(), secret.clone());
            match client.validate() {
                Ok(()) => jobs.send(Msg::ServerSaved(server, secret)),
                Err(e) => jobs.send(Msg::Error(crate::describe(&e))),
            }
            jobs.send(Msg::Busy(None));
        });
    }

    pub fn load_home(&self, client: Arc<ServerClient>) {
        self.spawn(move |jobs| {
            let id = client.server().id;
            match client.home_shelves() {
                Ok(shelves) => jobs.send(Msg::Shelves(id.clone(), shelves)),
                Err(e) => jobs.send(Msg::Error(crate::describe(&e))),
            }
            if let Ok(user) = client.user() {
                jobs.send(Msg::User(id, user));
            }
        });
    }

    pub fn load_platforms(&self, client: Arc<ServerClient>) {
        self.spawn(move |jobs| match client.platforms() {
            Ok(list) => jobs.send(Msg::Platforms(client.server().id, list)),
            Err(e) => jobs.send(Msg::Error(crate::describe(&e))),
        });
    }

    pub fn load_games(&self, client: Arc<ServerClient>, platform: Platform, offset: u32) {
        self.spawn(
            move |jobs| match client.games(platform.id.clone(), offset) {
                Ok(page) => jobs.send(Msg::Games(platform.id, page)),
                Err(e) => jobs.send(Msg::Error(crate::describe(&e))),
            },
        );
    }

    pub fn search(&self, clients: Vec<Arc<ServerClient>>, query: String) {
        self.spawn(move |jobs| {
            let mut found = Vec::new();
            for client in clients {
                match client.search(query.clone()) {
                    Ok(mut games) => found.append(&mut games),
                    Err(e) => jobs.send(Msg::Error(crate::describe(&e))),
                }
            }
            jobs.send(Msg::Search(query, found));
        });
    }

    pub fn load_detail(&self, client: Arc<ServerClient>, game: Game) {
        self.spawn(move |jobs| match client.detail(game) {
            Ok(detail) => jobs.send(Msg::Detail(Box::new(detail))),
            Err(e) => jobs.send(Msg::Error(crate::describe(&e))),
        });
    }

    pub fn cover(&self, url: String, headers: Vec<HttpHeader>) {
        self.covers_queue.lock().unwrap().push((url, headers));
    }

    fn cover_worker(&self) {
        loop {
            let next = self.covers_queue.lock().unwrap().pop();
            let Some((url, headers)) = next else {
                std::thread::sleep(std::time::Duration::from_millis(40));
                continue;
            };
            let request = gameshelf_core::HttpRequest::get(url.clone()).headers(&headers);
            let image = gameshelf_core::HttpTransport::send(&*self.transport, request)
                .ok()
                .filter(|r| r.status == 200)
                .and_then(|r| image::load_from_memory(&r.body).ok())
                .map(|img| {
                    let img = img.thumbnail(360, 480).to_rgba8();
                    egui::ColorImage::from_rgba_unmultiplied(
                        [img.width() as usize, img.height() as usize],
                        img.as_raw(),
                    )
                });
            self.send(Msg::Cover(url, image));
        }
    }

    /// Downloads a core from the libretro buildbot into the data folder.
    pub fn download_core(&self, name: &str) -> Result<PathBuf, String> {
        let target = CoreTarget::current().ok_or("Für dieses System gibt es keine Cores")?;
        let file = core_file_name(name.into(), target);
        let url = core_download_url(name.into(), target);
        let request = gameshelf_core::HttpRequest::get(url);
        let response = gameshelf_core::HttpTransport::send(&*self.transport, request)
            .map_err(|e| crate::describe(&e))?;
        if response.status != 200 {
            return Err(format!("Core {name}: HTTP {}", response.status));
        }
        let mut archive =
            zip::ZipArchive::new(std::io::Cursor::new(response.body)).map_err(|e| e.to_string())?;
        let mut entry = archive.by_name(&file).map_err(|e| e.to_string())?;
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes).map_err(|e| e.to_string())?;
        let dir = cores_dir(&self.data);
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let path = dir.join(&file);
        let partial = dir.join(format!("{file}.part"));
        fs::write(&partial, bytes).map_err(|e| e.to_string())?;
        fs::rename(&partial, &path).map_err(|e| e.to_string())?;
        Ok(path)
    }

    pub fn download_cores(&self, names: Vec<String>) {
        self.spawn(move |jobs| {
            let total = names.len();
            for (i, name) in names.iter().enumerate() {
                jobs.send(Msg::Busy(Some(format!(
                    "Core {} von {total}: {name}",
                    i + 1
                ))));
                if let Err(e) = jobs.download_core(name) {
                    jobs.send(Msg::Error(e));
                }
            }
            jobs.send(Msg::Busy(None));
            jobs.send(Msg::CoresChanged);
            jobs.send(Msg::Status(format!("{total} Cores geladen")));
        });
    }

    /// The emulator for a game: the preferred downloaded core, else the first
    /// core in the catalog (downloaded now), else a built-in emulator.
    fn emulator_for(&self, game: &Game, preferred: Option<String>) -> Result<Emulator, String> {
        let cores = usable_cores(&game.platform_slug);
        let mut ordered: Vec<&CoreDescriptor> = Vec::new();
        if let Some(p) = &preferred {
            ordered.extend(cores.iter().filter(|c| &c.name == p));
        }
        ordered.extend(
            cores
                .iter()
                .filter(|c| installed_core(&self.data, &c.name).is_some()),
        );
        ordered.extend(cores.iter());
        let native = game
            .system
            .or_else(|| native_system_for_file(game.file_name.clone()));
        if preferred.as_deref() == native.map(|s| s.emulator_tag())
            && let Some(system) = native
        {
            return Ok(Emulator::Native { system });
        }
        let mut last_error = None;
        for core in ordered {
            let path = match installed_core(&self.data, &core.name) {
                Some(p) => p,
                None => {
                    self.send(Msg::Busy(Some(format!(
                        "Lade Core {} …",
                        core.display_name
                    ))));
                    match self.download_core(&core.name) {
                        Ok(p) => p,
                        Err(e) => {
                            last_error = Some(e);
                            continue;
                        }
                    }
                }
            };
            return Ok(Emulator::Core {
                name: core.name.clone(),
                display: core.display_name.clone(),
                path: path.to_string_lossy().into(),
            });
        }
        if let Some(system) = native {
            return Ok(Emulator::Native { system });
        }
        Err(last_error
            .unwrap_or_else(|| format!("Für {} gibt es noch keinen Emulator", game.platform_name)))
    }

    fn download_rom(&self, client: &ServerClient, game: &Game) -> Result<(), String> {
        if self.library.is_downloaded(game.clone()) {
            return Ok(());
        }
        if game.multi_file {
            return Err("Spiele aus mehreren Dateien werden noch nicht unterstützt".into());
        }
        let request = client
            .rom_request(game.clone())
            .map_err(|e| crate::describe(&e))?;
        let mut response = self
            .transport
            .open(&request)
            .map_err(|e| crate::describe(&e))?;
        if response.status().as_u16() != 200 {
            return Err(format!("Download: HTTP {}", response.status().as_u16()));
        }
        let path = PathBuf::from(self.library.rom_path(game.clone()));
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let partial = path.with_extension("part");
        let mut out = fs::File::create(&partial).map_err(|e| e.to_string())?;
        let mut reader = response.body_mut().as_reader();
        let mut buffer = vec![0u8; 256 * 1024];
        let mut done: u64 = 0;
        let mut last_report = 0;
        loop {
            let n = reader.read(&mut buffer).map_err(|e| e.to_string())?;
            if n == 0 {
                break;
            }
            out.write_all(&buffer[..n]).map_err(|e| e.to_string())?;
            done += n as u64;
            let percent = (done * 100).checked_div(game.size_bytes).unwrap_or(0);
            if percent != last_report {
                last_report = percent;
                self.send(Msg::Busy(Some(format!(
                    "Lade {} … {percent} %",
                    game.title
                ))));
            }
        }
        out.flush().map_err(|e| e.to_string())?;
        fs::rename(&partial, &path).map_err(|e| e.to_string())?;
        self.library
            .add(game.clone())
            .map_err(|e| crate::describe(&e))?;
        Ok(())
    }

    pub fn download(&self, client: Arc<ServerClient>, game: Game) {
        self.spawn(move |jobs| {
            match jobs.download_rom(&client, &game) {
                Ok(()) => jobs.send(Msg::Status(format!("{} geladen", game.title))),
                Err(e) => jobs.send(Msg::Error(e)),
            }
            jobs.send(Msg::Busy(None));
        });
    }

    /// Download, pick the emulator, pull the save: then `Msg::Ready`.
    pub fn prepare(&self, client: Arc<ServerClient>, game: Game, preferred: Option<String>) {
        self.spawn(move |jobs| {
            jobs.send(Msg::Busy(Some(format!("Bereite {} vor …", game.title))));
            let result = jobs.download_rom(&client, &game).and_then(|()| {
                let emulator = jobs.emulator_for(&game, preferred)?;
                Ok(emulator)
            });
            let emulator = match result {
                Ok(e) => e,
                Err(e) => {
                    jobs.send(Msg::Busy(None));
                    jobs.send(Msg::Error(e));
                    return;
                }
            };
            jobs.send(Msg::Busy(Some("Gleiche Spielstand ab …".into())));
            let ready = jobs.before_play(&client, &game, &emulator);
            jobs.send(Msg::Busy(None));
            if ready {
                jobs.send(Msg::Ready(game, emulator));
            }
        });
    }

    /// Returns false when the user has to decide a conflict first.
    fn before_play(&self, client: &ServerClient, game: &Game, emulator: &Emulator) -> bool {
        let tag = emulator.tag();
        let path = self.library.save_path(game.clone(), tag.clone());
        let Ok(detail) = client.detail(game.clone()) else {
            return true; // offline: play with the local save
        };
        let record = self
            .library
            .entry(game.id.clone())
            .and_then(|e| e.save_sync);
        match plan_save_sync(save_file_hash(path.clone()), detail.saves, tag, record) {
            SaveSyncAction::UpToDate => {}
            SaveSyncAction::Download { remote } => self.pull(client, game, &remote, &path),
            SaveSyncAction::Upload { replace } => self.push(client, game, emulator, &path, replace),
            SaveSyncAction::Conflict { remote } => {
                self.send(Msg::Conflict(game.clone(), emulator.clone(), remote));
                return false;
            }
        }
        true
    }

    pub fn resolve_conflict(
        &self,
        client: Arc<ServerClient>,
        game: Game,
        emulator: Emulator,
        remote: RemoteSave,
        use_server: bool,
    ) {
        self.spawn(move |jobs| {
            let path = jobs.library.save_path(game.clone(), emulator.tag());
            if use_server {
                jobs.pull(&client, &game, &remote, &path);
            } else {
                let replace = (remote.emulator.as_deref() == Some(emulator.tag().as_str()))
                    .then(|| remote.id.clone());
                jobs.push(&client, &game, &emulator, &path, replace);
            }
            jobs.send(Msg::Ready(game, emulator));
        });
    }

    /// After playing: upload the save when it changed, never overwrite a newer one.
    pub fn after_play(&self, client: Arc<ServerClient>, game: Game, emulator: Emulator) {
        self.spawn(move |jobs| {
            let tag = emulator.tag();
            let path = jobs.library.save_path(game.clone(), tag.clone());
            if save_file_hash(path.clone()).is_none() {
                return;
            }
            let Ok(detail) = client.detail(game.clone()) else {
                jobs.send(Msg::Error(
                    "Spielstand nicht hochgeladen: Server nicht erreichbar. Beim nächsten Start erneut."
                        .into(),
                ));
                return;
            };
            let record = jobs.library.entry(game.id.clone()).and_then(|e| e.save_sync);
            match plan_save_sync(save_file_hash(path.clone()), detail.saves, tag, record) {
                SaveSyncAction::Upload { replace } => {
                    jobs.push(&client, &game, &emulator, &path, replace)
                }
                SaveSyncAction::Conflict { .. } => jobs.push(&client, &game, &emulator, &path, None),
                SaveSyncAction::UpToDate | SaveSyncAction::Download { .. } => {}
            }
        });
    }

    pub fn upload_state(
        &self,
        client: Arc<ServerClient>,
        game: Game,
        emulator: Emulator,
        path: String,
        previous: Option<String>,
        remember: Arc<Mutex<HashMap<String, String>>>,
    ) {
        self.spawn(move |jobs| {
            let key = format!("{}|{}", game.id, emulator.tag());
            let upload = |replace| {
                client.upload_save(
                    game.clone(),
                    SaveKind::State,
                    path.clone(),
                    emulator.tag(),
                    replace,
                )
            };
            let result = upload(previous.clone()).or_else(|e| {
                if previous.is_some() {
                    upload(None)
                } else {
                    Err(e)
                }
            });
            match result {
                Ok(saved) => {
                    remember.lock().unwrap().insert(key, saved.id);
                    jobs.send(Msg::Status("Zustand auf dem Server gesichert".into()));
                }
                Err(e) => jobs.send(Msg::Error(format!(
                    "Zustand nicht hochgeladen: {}",
                    crate::describe(&e)
                ))),
            }
        });
    }

    fn pull(&self, client: &ServerClient, game: &Game, remote: &RemoteSave, path: &str) {
        match client.download_save(remote.clone(), path.into()) {
            Ok(hash) => {
                let _ = self.library.set_sync_record(
                    game.id.clone(),
                    Some(SyncRecord {
                        remote_id: remote.id.clone(),
                        remote_updated_at: remote.updated_at,
                        local_hash: hash,
                    }),
                );
            }
            Err(e) => self.send(Msg::Error(format!(
                "Spielstand nicht geladen: {}",
                crate::describe(&e)
            ))),
        }
    }

    fn push(
        &self,
        client: &ServerClient,
        game: &Game,
        emulator: &Emulator,
        path: &str,
        replace: Option<String>,
    ) {
        let _ = self.library.add(game.clone());
        match client.upload_save(
            game.clone(),
            SaveKind::Save,
            path.into(),
            emulator.tag(),
            replace,
        ) {
            Ok(saved) => {
                let _ = self.library.set_sync_record(
                    game.id.clone(),
                    Some(SyncRecord {
                        remote_id: saved.id,
                        remote_updated_at: saved.updated_at,
                        local_hash: save_file_hash(path.into()).unwrap_or_default(),
                    }),
                );
                self.send(Msg::Status("Spielstand auf dem Server gesichert".into()));
            }
            Err(e) => self.send(Msg::Error(format!(
                "Spielstand nicht hochgeladen: {}",
                crate::describe(&e)
            ))),
        }
    }
}
