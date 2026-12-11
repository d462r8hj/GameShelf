//! A running game: the emulator session from the Rust core, its picture as a
//! texture and its sound through cpal.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use eframe::egui::{self, ColorImage, TextureHandle, TextureOptions};
use gameshelf_core::{AvInfo, EmulatorKind, EmulatorSession, Game};

use crate::jobs::Emulator;

pub struct Player {
    pub game: Game,
    pub emulator: Emulator,
    pub state_path: String,
    session: Arc<EmulatorSession>,
    av: AvInfo,
    texture: Option<TextureHandle>,
    audio: Option<Audio>,
    last: Instant,
    owed: f64,
    pub started: Instant,
    pub paused: bool,
    pub menu_selection: usize,
    pub notice: Option<(String, Instant)>,
}

impl Player {
    pub fn open(
        game: Game,
        emulator: Emulator,
        rom_path: String,
        save_path: String,
        state_path: String,
        system_dir: String,
    ) -> Result<Player, String> {
        let kind = match &emulator {
            Emulator::Native { system, .. } => EmulatorKind::Native { system: *system },
            Emulator::Core { path, .. } => EmulatorKind::Libretro {
                core_path: path.clone(),
                system_dir,
                options: vec![],
            },
        };
        let session =
            EmulatorSession::open(kind, rom_path, save_path).map_err(|e| crate::describe(&e))?;
        let av = session.av_info().map_err(|e| crate::describe(&e))?;
        let audio = Audio::start(av.sample_rate)
            .map_err(|e| eprintln!("audio: {e}"))
            .ok();
        Ok(Player {
            game,
            emulator,
            state_path,
            session,
            av,
            texture: None,
            audio,
            last: Instant::now(),
            owed: 0.0,
            started: Instant::now(),
            paused: false,
            menu_selection: 0,
            notice: None,
        })
    }

    /// Runs the frames that are due and updates the picture.
    pub fn step(&mut self, ctx: &egui::Context, buttons: u32) {
        let now = Instant::now();
        let elapsed = (now - self.last).as_secs_f64();
        self.last = now;
        if self.paused {
            self.owed = 0.0;
            return;
        }
        self.owed += elapsed * self.av.fps;
        // After a hitch, catch up a little but never spiral.
        let frames = (self.owed.floor() as u32).min(3);
        if self.owed > 4.0 {
            self.owed = 0.0;
        } else {
            self.owed -= frames as f64;
        }
        let mut last = None;
        for _ in 0..frames {
            match self.session.run_frame(buttons) {
                Ok(frame) => {
                    if let Some(audio) = &self.audio {
                        audio.push(&frame.audio, self.av.sample_rate);
                    }
                    last = Some(frame);
                }
                Err(e) => {
                    self.notice = Some((crate::describe(&e), Instant::now()));
                    self.paused = true;
                    break;
                }
            }
        }
        if let Some(frame) = last
            && frame.width > 0
            && frame.rgba.len() == (frame.width * frame.height * 4) as usize
        {
            let image = ColorImage::from_rgba_unmultiplied(
                [frame.width as usize, frame.height as usize],
                &frame.rgba,
            );
            match &mut self.texture {
                Some(t) => t.set(image, TextureOptions::NEAREST),
                None => {
                    self.texture = Some(ctx.load_texture("game", image, TextureOptions::NEAREST))
                }
            }
        }
    }

    /// Draws the game picture, as large as fits with the core's aspect ratio.
    pub fn draw(&self, ui: &mut egui::Ui) {
        let rect = ui.max_rect();
        ui.painter().rect_filled(rect, 0.0, egui::Color32::BLACK);
        let Some(texture) = &self.texture else { return };
        let aspect = if self.av.aspect_ratio > 0.0 {
            self.av.aspect_ratio
        } else {
            let [w, h] = texture.resolution();
            w as f32 / h as f32
        };
        let mut size = egui::vec2(rect.width(), rect.width() / aspect);
        if size.y > rect.height() {
            size = egui::vec2(rect.height() * aspect, rect.height());
        }
        let target = egui::Rect::from_center_size(rect.center(), size);
        ui.painter().image(
            texture.id(),
            target,
            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
            egui::Color32::WHITE,
        );
    }

    pub fn save_state(&self) -> Result<(), String> {
        self.session
            .save_state(self.state_path.clone())
            .map_err(|e| crate::describe(&e))
    }

    pub fn load_state(&self) -> Result<(), String> {
        self.session
            .load_state(self.state_path.clone())
            .map_err(|e| crate::describe(&e))
    }

    pub fn reset(&self) {
        let _ = self.session.reset();
    }

    pub fn set_paused(&mut self, paused: bool) {
        self.paused = paused;
        if let Some(audio) = &self.audio {
            audio.clear();
        }
    }

    /// Writes the battery save and stops the emulator.
    pub fn close(self) -> u64 {
        let _ = self.session.flush_save();
        self.session.close();
        self.started.elapsed().as_secs()
    }
}

/// Stereo output with a small ring buffer, resampled from the core's rate.
struct Audio {
    _stream: cpal::Stream,
    buffer: Arc<Mutex<Ring>>,
    rate: f64,
}

struct Ring {
    samples: VecDeque<(f32, f32)>,
    capacity: usize,
    /// Position between two input frames, for linear resampling.
    phase: f64,
    previous: (f32, f32),
}

impl Audio {
    fn start(_source_rate: f64) -> Result<Audio, String> {
        let host = cpal::default_host();
        let device = host.default_output_device().ok_or("kein Audioausgang")?;
        let config = device.default_output_config().map_err(|e| e.to_string())?;
        let rate = f64::from(config.sample_rate());
        let channels = config.channels() as usize;
        let buffer = Arc::new(Mutex::new(Ring {
            samples: VecDeque::new(),
            capacity: (rate * 0.15) as usize,
            phase: 0.0,
            previous: (0.0, 0.0),
        }));
        let format = config.sample_format();
        let config: cpal::StreamConfig = config.into();
        let stream = match format {
            cpal::SampleFormat::F32 => build::<f32>(&device, &config, channels, buffer.clone()),
            cpal::SampleFormat::I16 => build::<i16>(&device, &config, channels, buffer.clone()),
            cpal::SampleFormat::U16 => build::<u16>(&device, &config, channels, buffer.clone()),
            cpal::SampleFormat::I32 => build::<i32>(&device, &config, channels, buffer.clone()),
            other => return Err(format!("Audioformat {other:?} nicht unterstützt")),
        }?;
        stream.play().map_err(|e| e.to_string())?;
        Ok(Audio {
            _stream: stream,
            buffer,
            rate,
        })
    }

    /// Adds interleaved stereo samples at `source_rate`.
    fn push(&self, interleaved: &[f32], source_rate: f64) {
        if source_rate <= 0.0 {
            return;
        }
        let step = source_rate / self.rate;
        let mut ring = self.buffer.lock().unwrap();
        for pair in interleaved.as_chunks::<2>().0 {
            let next = (pair[0], pair[1]);
            while ring.phase < 1.0 {
                let t = ring.phase as f32;
                let (a, b) = ring.previous;
                let sample = (a + (next.0 - a) * t, b + (next.1 - b) * t);
                if ring.samples.len() >= ring.capacity {
                    ring.samples.pop_front();
                }
                ring.samples.push_back(sample);
                ring.phase += step;
            }
            ring.phase -= 1.0;
            ring.previous = next;
        }
    }

    fn clear(&self) {
        self.buffer.lock().unwrap().samples.clear();
    }
}

fn build<T>(
    device: &cpal::Device,
    config: &cpal::StreamConfig,
    channels: usize,
    buffer: Arc<Mutex<Ring>>,
) -> Result<cpal::Stream, String>
where
    T: cpal::SizedSample + cpal::FromSample<f32>,
{
    device
        .build_output_stream(
            *config,
            move |data: &mut [T], _| {
                let mut ring = buffer.lock().unwrap();
                for frame in data.chunks_mut(channels) {
                    let (l, r) = ring.samples.pop_front().unwrap_or((0.0, 0.0));
                    for (i, out) in frame.iter_mut().enumerate() {
                        let value = match i {
                            0 => l,
                            1 => r,
                            _ => 0.0,
                        };
                        *out = T::from_sample(value);
                    }
                }
            },
            |e| eprintln!("audio: {e}"),
            None,
        )
        .map_err(|e| e.to_string())
}
