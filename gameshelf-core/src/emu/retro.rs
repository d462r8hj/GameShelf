//! A RetroArch core behind the [`Machine`] interface. Battery saves are
//! RetroArch's `.srm` format (the core's raw save memory), so they can be
//! shared through RomM with RetroArch on other devices.

use std::path::{Path, PathBuf};

use gameshelf_libretro::Session;

use super::{AvInfo, CoreOption, Machine, VideoFrame, write_atomically};
use crate::error::{CoreError, Result};

pub fn error(error: gameshelf_libretro::Error) -> CoreError {
    super::emulator_error(error)
}

pub struct Retro {
    session: Session,
    save_path: PathBuf,
}

impl Retro {
    pub fn open(
        core: &Path,
        rom: &Path,
        save: &Path,
        system_dir: &Path,
        options: &[CoreOption],
    ) -> Result<Retro> {
        std::fs::create_dir_all(system_dir)?;
        let save_dir = save.parent().unwrap_or(Path::new("."));
        std::fs::create_dir_all(save_dir)?;
        let variables: Vec<(String, String)> = options
            .iter()
            .map(|o| (o.key.clone(), o.value.clone()))
            .collect();
        let mut session =
            Session::open(core, rom, system_dir, save_dir, &variables).map_err(error)?;
        if let Ok(bytes) = std::fs::read(save) {
            session.load_save_ram(&bytes);
        }
        Ok(Retro {
            session,
            save_path: save.to_path_buf(),
        })
    }
}

impl Machine for Retro {
    fn av_info(&self) -> AvInfo {
        let av = self.session.av_info();
        AvInfo {
            width: av.width,
            height: av.height,
            aspect_ratio: av.aspect_ratio,
            fps: av.fps,
            sample_rate: av.sample_rate,
        }
    }

    fn run_frame(&mut self, buttons: u32) -> Result<VideoFrame> {
        self.session.run(buttons);
        let audio = self
            .session
            .take_audio()
            .into_iter()
            .map(|s| f32::from(s) / 32768.0)
            .collect();
        Ok(self.session.with_frame(|width, height, rgba| VideoFrame {
            width,
            height,
            rgba: rgba.to_vec(),
            audio,
        }))
    }

    fn flush_save(&mut self) -> Result<()> {
        match self.session.save_ram() {
            Some(bytes)
                if bytes.iter().any(|b| *b != 0 && *b != 0xff) || self.save_path.exists() =>
            {
                write_atomically(&self.save_path, &bytes)
            }
            _ => Ok(()),
        }
    }

    fn save_state(&mut self) -> Result<Vec<u8>> {
        self.session.serialize().map_err(error)
    }

    fn load_state(&mut self, state: &[u8]) -> Result<()> {
        self.session.unserialize(state).map_err(error)
    }

    fn reset(&mut self) {
        self.session.reset();
    }
}
