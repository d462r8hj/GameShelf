//! Game Boy and Game Boy Color, built in: mizu-core (always in Color mode,
//! which also plays original Game Boy games).
//!
//! mizu writes the battery save only when the emulator is dropped, so
//! `flush_save` saves a state, rebuilds the emulator and restores the state.

use std::io::Cursor;
use std::path::{Path, PathBuf};

use mizu_core::{GameBoy as Mizu, GameBoyConfig, JoypadButton};

use super::{AvInfo, Machine, VideoFrame, button, emulator_error};
use crate::error::Result;

const WIDTH: u32 = 160;
const HEIGHT: u32 = 144;

pub struct GameBoy {
    machine: Option<Mizu>,
    rom: PathBuf,
    save: PathBuf,
    held: u32,
}

fn build(rom: &Path, save: &Path) -> Result<Mizu> {
    if let Some(parent) = save.parent() {
        std::fs::create_dir_all(parent)?;
    }
    Mizu::builder(rom)
        .config(GameBoyConfig { is_dmg: false })
        .sram_file(save)
        .save_on_shutdown(true)
        .build()
        .map_err(emulator_error)
}

impl GameBoy {
    pub fn open(rom: &Path, save: &Path) -> Result<GameBoy> {
        Ok(GameBoy {
            machine: Some(build(rom, save)?),
            rom: rom.to_path_buf(),
            save: save.to_path_buf(),
            held: 0,
        })
    }

    fn machine(&mut self) -> Result<&mut Mizu> {
        self.machine
            .as_mut()
            .ok_or_else(|| emulator_error("the Game Boy is not running"))
    }
}

const MAP: [(u32, JoypadButton); 8] = [
    (button::A, JoypadButton::A),
    (button::B, JoypadButton::B),
    (button::SELECT, JoypadButton::Select),
    (button::START, JoypadButton::Start),
    (button::UP, JoypadButton::Up),
    (button::DOWN, JoypadButton::Down),
    (button::LEFT, JoypadButton::Left),
    (button::RIGHT, JoypadButton::Right),
];

#[allow(clippy::chunks_exact_to_as_chunks)] // the remainder-free form reads the same here
impl Machine for GameBoy {
    fn av_info(&self) -> AvInfo {
        AvInfo {
            width: WIDTH,
            height: HEIGHT,
            aspect_ratio: 10.0 / 9.0,
            fps: 59.7275,
            sample_rate: 44_100.0,
        }
    }

    fn run_frame(&mut self, buttons: u32) -> Result<VideoFrame> {
        let held = self.held;
        let machine = self.machine()?;
        for (bit, pad) in MAP {
            match (buttons & bit != 0, held & bit != 0) {
                (true, false) => machine.press_joypad(pad),
                (false, true) => machine.release_joypad(pad),
                _ => {}
            }
        }
        machine.clock_for_frame();
        let rgb = machine.screen_buffer();
        let mut rgba = Vec::with_capacity(rgb.len() / 3 * 4);
        for pixel in rgb.chunks_exact(3) {
            rgba.extend_from_slice(&[pixel[0], pixel[1], pixel[2], 255]);
        }
        // mizu pushes right, then left.
        let audio = machine
            .audio_buffers()
            .all()
            .chunks_exact(2)
            .flat_map(|rl| [rl[1], rl[0]])
            .collect();
        self.held = buttons;
        Ok(VideoFrame {
            width: WIDTH,
            height: HEIGHT,
            rgba,
            audio,
        })
    }

    fn flush_save(&mut self) -> Result<()> {
        let state = self.save_state()?;
        self.machine = None; // writes the battery save
        let mut machine = build(&self.rom, &self.save)?;
        machine
            .load_state(Cursor::new(state))
            .map_err(emulator_error)?;
        self.machine = Some(machine);
        self.held = 0;
        Ok(())
    }

    fn save_state(&mut self) -> Result<Vec<u8>> {
        let mut bytes = Vec::new();
        self.machine()?
            .save_state(&mut bytes)
            .map_err(emulator_error)?;
        Ok(bytes)
    }

    fn load_state(&mut self, state: &[u8]) -> Result<()> {
        self.machine()?
            .load_state(Cursor::new(state))
            .map_err(emulator_error)
    }

    fn reset(&mut self) {
        // mizu has no reset: start the cartridge again (the save is written first).
        self.machine = None;
        self.machine = build(&self.rom, &self.save).ok();
        self.held = 0;
    }
}
