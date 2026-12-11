//! NES, built in: tetanes-core.

use std::path::{Path, PathBuf};

use tetanes_core::control_deck::{Config, ControlDeck};
use tetanes_core::input::{JoypadBtn, Player};

use super::{AvInfo, Machine, VideoFrame, button, emulator_error, write_atomically};
use crate::error::Result;

const SAMPLE_RATE: f32 = 44_100.0;
const WIDTH: u32 = 256;
const HEIGHT: u32 = 240;

pub struct Nes {
    deck: ControlDeck,
    save_path: PathBuf,
}

impl Nes {
    pub fn open(rom: &Path, save: &Path) -> Result<Nes> {
        // No `sram_dir`: GameShelf owns the save files.
        let mut config = Config::default();
        config.sram_dir = None;
        let mut deck = ControlDeck::with_config(config);
        deck.set_sample_rate(SAMPLE_RATE);
        let mut file = std::fs::File::open(rom)?;
        let name = rom
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("game")
            .to_string();
        deck.load_rom(name, &mut file).map_err(emulator_error)?;
        if deck.cart_battery_backed() == Some(true)
            && let Ok(bytes) = std::fs::read(save)
        {
            deck.set_sram(&bytes);
        }
        Ok(Nes {
            deck,
            save_path: save.to_path_buf(),
        })
    }
}

impl Machine for Nes {
    fn av_info(&self) -> AvInfo {
        AvInfo {
            width: WIDTH,
            height: HEIGHT,
            aspect_ratio: 4.0 / 3.0,
            fps: 60.0988,
            sample_rate: f64::from(SAMPLE_RATE),
        }
    }

    fn run_frame(&mut self, buttons: u32) -> Result<VideoFrame> {
        let pad = self.deck.joypad_mut(Player::One);
        for (bit, btn) in [
            (button::A, JoypadBtn::A),
            (button::B, JoypadBtn::B),
            (button::SELECT, JoypadBtn::Select),
            (button::START, JoypadBtn::Start),
            (button::UP, JoypadBtn::Up),
            (button::DOWN, JoypadBtn::Down),
            (button::LEFT, JoypadBtn::Left),
            (button::RIGHT, JoypadBtn::Right),
        ] {
            pad.set_button(btn, buttons & bit != 0);
        }
        let _ = self.deck.clock_frame().map_err(emulator_error)?;
        let audio = self
            .deck
            .audio_samples()
            .iter()
            .flat_map(|s| [*s, *s])
            .collect();
        self.deck.clear_audio_samples();
        Ok(VideoFrame {
            width: WIDTH,
            height: HEIGHT,
            rgba: self.deck.frame_buffer().to_vec(),
            audio,
        })
    }

    fn flush_save(&mut self) -> Result<()> {
        if self.deck.cart_battery_backed() != Some(true) {
            return Ok(());
        }
        let mut bytes = Vec::new();
        self.deck.save_sram(&mut bytes).map_err(emulator_error)?;
        if bytes.is_empty() {
            return Ok(());
        }
        write_atomically(&self.save_path, &bytes)
    }

    fn save_state(&mut self) -> Result<Vec<u8>> {
        let mut bytes = Vec::new();
        self.deck.save_state(&mut bytes).map_err(emulator_error)?;
        Ok(bytes)
    }

    fn load_state(&mut self, state: &[u8]) -> Result<()> {
        self.deck.load_state(state).map_err(emulator_error)
    }

    fn reset(&mut self) {
        self.deck.reset(tetanes_core::common::ResetKind::Soft);
    }
}
