//! Running games.
//!
//! Two kinds of emulator share one interface:
//! - built-in, pure Rust: NES (tetanes-core) and Game Boy / Color (mizu-core);
//! - any RetroArch core (libretro), loaded from a library the app ships.
//!
//! Each [`EmulatorSession`] owns one thread on which the emulator lives (the
//! Game Boy core and the libretro frontend are not `Send`). The app calls
//! [`EmulatorSession::run_frame`] once per video frame and gets the picture
//! (RGBA) and the audio of that frame (interleaved stereo `f32`).

mod gb;
mod nes;
mod retro;

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread::JoinHandle;

use crate::error::{CoreError, Result};
use crate::model::System;

/// Bit `n` of a button mask is libretro joypad id `n`.
pub mod button {
    pub const B: u32 = 1 << 0;
    pub const Y: u32 = 1 << 1;
    pub const SELECT: u32 = 1 << 2;
    pub const START: u32 = 1 << 3;
    pub const UP: u32 = 1 << 4;
    pub const DOWN: u32 = 1 << 5;
    pub const LEFT: u32 = 1 << 6;
    pub const RIGHT: u32 = 1 << 7;
    pub const A: u32 = 1 << 8;
    pub const X: u32 = 1 << 9;
    pub const L: u32 = 1 << 10;
    pub const R: u32 = 1 << 11;
    pub const L2: u32 = 1 << 12;
    pub const R2: u32 = 1 << 13;
    pub const L3: u32 = 1 << 14;
    pub const R3: u32 = 1 << 15;
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct AvInfo {
    pub width: u32,
    pub height: u32,
    pub aspect_ratio: f32,
    pub fps: f64,
    pub sample_rate: f64,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct VideoFrame {
    pub width: u32,
    pub height: u32,
    /// RGBA, `width * height * 4` bytes.
    pub rgba: Vec<u8>,
    /// Interleaved stereo at [`AvInfo::sample_rate`].
    pub audio: Vec<f32>,
}

/// What every emulator does. Lives on the session's thread.
trait Machine {
    fn av_info(&self) -> AvInfo;
    fn run_frame(&mut self, buttons: u32) -> Result<VideoFrame>;
    /// Writes the battery save to the session's save file.
    fn flush_save(&mut self) -> Result<()>;
    fn save_state(&mut self) -> Result<Vec<u8>>;
    fn load_state(&mut self, state: &[u8]) -> Result<()>;
    fn reset(&mut self);
}

/// How a session is started.
#[derive(Debug, Clone, PartialEq, uniffi::Enum)]
pub enum EmulatorKind {
    /// Built into GameShelf (Rust).
    Native { system: System },
    /// A RetroArch core at `core_path`; `system_dir` holds its BIOS files.
    Libretro {
        core_path: String,
        system_dir: String,
        options: Vec<CoreOption>,
    },
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct CoreOption {
    pub key: String,
    pub value: String,
}

/// Name, version and file extensions of a RetroArch core, read without starting it.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct LibretroCoreInfo {
    pub name: String,
    pub version: String,
    pub extensions: Vec<String>,
}

#[uniffi::export]
pub fn probe_libretro_core(core_path: String) -> Result<LibretroCoreInfo> {
    let info = gameshelf_libretro::probe(Path::new(&core_path)).map_err(retro::error)?;
    Ok(LibretroCoreInfo {
        name: info.name,
        version: info.version,
        extensions: info.extensions,
    })
}

enum Command {
    AvInfo(Sender<AvInfo>),
    Frame(u32, Sender<Result<VideoFrame>>),
    Flush(Sender<Result<()>>),
    SaveState(Sender<Result<Vec<u8>>>),
    LoadState(Vec<u8>, Sender<Result<()>>),
    Reset,
}

#[derive(uniffi::Object)]
pub struct EmulatorSession {
    commands: Mutex<Option<Sender<Command>>>,
    thread: Mutex<Option<JoinHandle<()>>>,
}

fn gone() -> CoreError {
    CoreError::Emulator {
        detail: "the game was closed".into(),
    }
}

#[uniffi::export]
impl EmulatorSession {
    /// Starts the game at `rom_path`. The battery save lives at `save_path`
    /// (read at start when it exists, written by `flush_save` and `close`).
    #[uniffi::constructor]
    pub fn open(
        kind: EmulatorKind,
        rom_path: String,
        save_path: String,
    ) -> Result<std::sync::Arc<Self>> {
        let (commands, receiver) = channel::<Command>();
        let (ready_tx, ready_rx) = channel::<Result<()>>();
        let thread = std::thread::Builder::new()
            .name("gameshelf-emulator".into())
            .stack_size(8 * 1024 * 1024)
            .spawn(move || {
                let rom = PathBuf::from(rom_path);
                let save = PathBuf::from(save_path);
                let machine: Result<Box<dyn Machine>> = match kind {
                    EmulatorKind::Native {
                        system: System::Nes,
                    } => nes::Nes::open(&rom, &save).map(|m| Box::new(m) as Box<dyn Machine>),
                    EmulatorKind::Native {
                        system: System::GameBoy | System::GameBoyColor,
                    } => gb::GameBoy::open(&rom, &save).map(|m| Box::new(m) as Box<dyn Machine>),
                    EmulatorKind::Libretro {
                        core_path,
                        system_dir,
                        options,
                    } => retro::Retro::open(
                        Path::new(&core_path),
                        &rom,
                        &save,
                        Path::new(&system_dir),
                        &options,
                    )
                    .map(|m| Box::new(m) as Box<dyn Machine>),
                };
                match machine {
                    Ok(machine) => {
                        let _ = ready_tx.send(Ok(()));
                        serve(machine, receiver);
                    }
                    Err(error) => {
                        let _ = ready_tx.send(Err(error));
                    }
                }
            })
            .map_err(|e| CoreError::Emulator {
                detail: e.to_string(),
            })?;
        ready_rx.recv().map_err(|_| gone())??;
        Ok(std::sync::Arc::new(EmulatorSession {
            commands: Mutex::new(Some(commands)),
            thread: Mutex::new(Some(thread)),
        }))
    }

    pub fn av_info(&self) -> Result<AvInfo> {
        let (tx, rx) = channel();
        self.send(Command::AvInfo(tx))?;
        rx.recv().map_err(|_| gone())
    }

    /// Runs one frame with `buttons` held (bit n = libretro joypad id n).
    pub fn run_frame(&self, buttons: u32) -> Result<VideoFrame> {
        let (tx, rx) = channel();
        self.send(Command::Frame(buttons, tx))?;
        rx.recv().map_err(|_| gone())?
    }

    /// Writes the battery save now (when the app goes to the background).
    pub fn flush_save(&self) -> Result<()> {
        let (tx, rx) = channel();
        self.send(Command::Flush(tx))?;
        rx.recv().map_err(|_| gone())?
    }

    pub fn save_state(&self, path: String) -> Result<()> {
        let (tx, rx) = channel();
        self.send(Command::SaveState(tx))?;
        let state = rx.recv().map_err(|_| gone())??;
        write_atomically(Path::new(&path), &state)
    }

    pub fn load_state(&self, path: String) -> Result<()> {
        let state = std::fs::read(&path)?;
        let (tx, rx) = channel();
        self.send(Command::LoadState(state, tx))?;
        rx.recv().map_err(|_| gone())?
    }

    pub fn reset(&self) -> Result<()> {
        self.send(Command::Reset)
    }

    /// Saves and stops the game. The session cannot be used afterwards.
    pub fn close(&self) {
        let sender = self.commands.lock().ok().and_then(|mut c| c.take());
        drop(sender); // ends the thread's loop, which flushes the save
        if let Some(thread) = self.thread.lock().ok().and_then(|mut t| t.take()) {
            let _ = thread.join();
        }
    }
}

impl EmulatorSession {
    fn send(&self, command: Command) -> Result<()> {
        let guard = self.commands.lock().map_err(|_| gone())?;
        guard
            .as_ref()
            .ok_or_else(gone)?
            .send(command)
            .map_err(|_| gone())
    }
}

impl Drop for EmulatorSession {
    fn drop(&mut self) {
        self.close();
    }
}

fn serve(mut machine: Box<dyn Machine>, commands: Receiver<Command>) {
    while let Ok(command) = commands.recv() {
        match command {
            Command::AvInfo(reply) => {
                let _ = reply.send(machine.av_info());
            }
            Command::Frame(buttons, reply) => {
                let _ = reply.send(machine.run_frame(buttons));
            }
            Command::Flush(reply) => {
                let _ = reply.send(machine.flush_save());
            }
            Command::SaveState(reply) => {
                let _ = reply.send(machine.save_state());
            }
            Command::LoadState(state, reply) => {
                let _ = reply.send(machine.load_state(&state));
            }
            Command::Reset => machine.reset(),
        }
    }
    let _ = machine.flush_save();
}

/// Writes through a temporary file, so a crash never leaves half a save.
pub(crate) fn write_atomically(path: &Path, data: &[u8]) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let temp = path.with_extension("tmp");
    std::fs::write(&temp, data)?;
    std::fs::rename(&temp, path)?;
    Ok(())
}

/// Maps a game's file name to a built-in emulator, if one plays it.
#[uniffi::export]
pub fn native_system_for_file(file_name: String) -> Option<System> {
    Path::new(&file_name)
        .extension()
        .and_then(|e| e.to_str())
        .and_then(System::from_extension)
}

pub(crate) fn emulator_error(detail: impl ToString) -> CoreError {
    CoreError::Emulator {
        detail: detail.to_string(),
    }
}
