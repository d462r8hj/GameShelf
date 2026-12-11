//! A minimal libretro frontend.
//!
//! Loads a RetroArch core (a `*_libretro*.dylib` / `.so`), feeds it a game and
//! runs it one frame at a time. Video arrives as RGBA, audio as interleaved
//! stereo `i16` at the core's own sample rate.
//!
//! libretro callbacks carry no context pointer, so the frontend state lives in a
//! thread-local: a [`Session`] must be created, used and dropped on one thread
//! (it is `!Send`), and only one session may exist per thread. GameShelf runs
//! each game on its own emulation thread.
//!
//! Not supported (on purpose, for the iPod touch class of hardware): hardware
//! rendering (OpenGL / Vulkan cores), JIT, subsystems and disk control.

use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::{CStr, CString, c_char, c_uint, c_void};
use std::marker::PhantomData;
use std::path::Path;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("could not load the core: {0}")]
    Load(String),
    #[error("the core does not implement libretro API version 1")]
    ApiVersion,
    #[error("the core could not load the game")]
    LoadGame,
    #[error("another libretro session is already running on this thread")]
    Busy,
    #[error("the core cannot save states")]
    Serialize,
    #[error("the save state does not fit this game or core")]
    Unserialize,
    #[error("{0}")]
    Io(#[from] std::io::Error),
}

pub type Result<T> = std::result::Result<T, Error>;

// ---- C types -----------------------------------------------------------------

#[repr(C)]
struct RetroSystemInfo {
    library_name: *const c_char,
    library_version: *const c_char,
    valid_extensions: *const c_char,
    need_fullpath: bool,
    block_extract: bool,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct RetroGameGeometry {
    base_width: c_uint,
    base_height: c_uint,
    max_width: c_uint,
    max_height: c_uint,
    aspect_ratio: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct RetroSystemTiming {
    fps: f64,
    sample_rate: f64,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct RetroSystemAvInfo {
    geometry: RetroGameGeometry,
    timing: RetroSystemTiming,
}

#[repr(C)]
struct RetroGameInfo {
    path: *const c_char,
    data: *const c_void,
    size: usize,
    meta: *const c_char,
}

#[repr(C)]
struct RetroVariable {
    key: *const c_char,
    value: *const c_char,
}

type EnvironmentFn = unsafe extern "C" fn(cmd: c_uint, data: *mut c_void) -> bool;
type VideoRefreshFn =
    unsafe extern "C" fn(data: *const c_void, width: c_uint, height: c_uint, pitch: usize);
type AudioSampleFn = unsafe extern "C" fn(left: i16, right: i16);
type AudioSampleBatchFn = unsafe extern "C" fn(data: *const i16, frames: usize) -> usize;
type InputPollFn = unsafe extern "C" fn();
type InputStateFn =
    unsafe extern "C" fn(port: c_uint, device: c_uint, index: c_uint, id: c_uint) -> i16;

/// The core's entry points, copied out of the library (which outlives them).
struct Api {
    set_environment: unsafe extern "C" fn(EnvironmentFn),
    set_video_refresh: unsafe extern "C" fn(VideoRefreshFn),
    set_audio_sample: unsafe extern "C" fn(AudioSampleFn),
    set_audio_sample_batch: unsafe extern "C" fn(AudioSampleBatchFn),
    set_input_poll: unsafe extern "C" fn(InputPollFn),
    set_input_state: unsafe extern "C" fn(InputStateFn),
    init: unsafe extern "C" fn(),
    deinit: unsafe extern "C" fn(),
    api_version: unsafe extern "C" fn() -> c_uint,
    get_system_info: unsafe extern "C" fn(*mut RetroSystemInfo),
    get_system_av_info: unsafe extern "C" fn(*mut RetroSystemAvInfo),
    set_controller_port_device: unsafe extern "C" fn(c_uint, c_uint),
    reset: unsafe extern "C" fn(),
    run: unsafe extern "C" fn(),
    serialize_size: unsafe extern "C" fn() -> usize,
    serialize: unsafe extern "C" fn(*mut c_void, usize) -> bool,
    unserialize: unsafe extern "C" fn(*const c_void, usize) -> bool,
    load_game: unsafe extern "C" fn(*const RetroGameInfo) -> bool,
    unload_game: unsafe extern "C" fn(),
    get_memory_data: unsafe extern "C" fn(c_uint) -> *mut c_void,
    get_memory_size: unsafe extern "C" fn(c_uint) -> usize,
}

struct Core {
    api: Api,
    _library: libloading::Library,
}

impl Core {
    fn open(path: &Path) -> Result<Core> {
        // SAFETY: loading a library runs its initialisers. The caller chose this
        // file as a libretro core; nothing else can be checked before loading.
        let library =
            unsafe { libloading::Library::new(path) }.map_err(|e| Error::Load(e.to_string()))?;
        macro_rules! sym {
            ($name:literal) => {
                // SAFETY: the symbol has the signature the libretro API defines,
                // and the copied pointer never outlives `library` (both live in `Core`).
                *unsafe { library.get($name) }.map_err(|e| Error::Load(e.to_string()))?
            };
        }
        let api = Api {
            set_environment: sym!(b"retro_set_environment\0"),
            set_video_refresh: sym!(b"retro_set_video_refresh\0"),
            set_audio_sample: sym!(b"retro_set_audio_sample\0"),
            set_audio_sample_batch: sym!(b"retro_set_audio_sample_batch\0"),
            set_input_poll: sym!(b"retro_set_input_poll\0"),
            set_input_state: sym!(b"retro_set_input_state\0"),
            init: sym!(b"retro_init\0"),
            deinit: sym!(b"retro_deinit\0"),
            api_version: sym!(b"retro_api_version\0"),
            get_system_info: sym!(b"retro_get_system_info\0"),
            get_system_av_info: sym!(b"retro_get_system_av_info\0"),
            set_controller_port_device: sym!(b"retro_set_controller_port_device\0"),
            reset: sym!(b"retro_reset\0"),
            run: sym!(b"retro_run\0"),
            serialize_size: sym!(b"retro_serialize_size\0"),
            serialize: sym!(b"retro_serialize\0"),
            unserialize: sym!(b"retro_unserialize\0"),
            load_game: sym!(b"retro_load_game\0"),
            unload_game: sym!(b"retro_unload_game\0"),
            get_memory_data: sym!(b"retro_get_memory_data\0"),
            get_memory_size: sym!(b"retro_get_memory_size\0"),
        };
        Ok(Core {
            api,
            _library: library,
        })
    }

    fn system_info(&self) -> CoreInfo {
        let mut info = RetroSystemInfo {
            library_name: std::ptr::null(),
            library_version: std::ptr::null(),
            valid_extensions: std::ptr::null(),
            need_fullpath: false,
            block_extract: false,
        };
        // SAFETY: the core fills a struct we own; may be called before retro_init.
        unsafe { (self.api.get_system_info)(&mut info) };
        CoreInfo {
            name: c_text(info.library_name),
            version: c_text(info.library_version),
            extensions: c_text(info.valid_extensions)
                .split('|')
                .filter(|e| !e.is_empty())
                .map(|e| e.to_ascii_lowercase())
                .collect(),
            need_fullpath: info.need_fullpath,
        }
    }
}

fn c_text(pointer: *const c_char) -> String {
    if pointer.is_null() {
        return String::new();
    }
    // SAFETY: libretro strings are NUL-terminated and static for the core's lifetime.
    unsafe { CStr::from_ptr(pointer) }
        .to_string_lossy()
        .into_owned()
}

// ---- Public API ----------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub struct CoreInfo {
    pub name: String,
    pub version: String,
    /// Lower case, without dots.
    pub extensions: Vec<String>,
    pub need_fullpath: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct AvInfo {
    pub width: u32,
    pub height: u32,
    pub aspect_ratio: f32,
    pub fps: f64,
    pub sample_rate: f64,
}

/// Reads a core's name and file extensions without starting it.
pub fn probe(core: &Path) -> Result<CoreInfo> {
    let core = Core::open(core)?;
    // SAFETY: plain call into the loaded core.
    if unsafe { (core.api.api_version)() } != 1 {
        return Err(Error::ApiVersion);
    }
    Ok(core.system_info())
}

/// Joypad button ids, as libretro numbers them. Bit `n` of the `buttons` mask
/// passed to [`Session::run`] is button id `n`.
pub mod button {
    pub const B: u32 = 0;
    pub const Y: u32 = 1;
    pub const SELECT: u32 = 2;
    pub const START: u32 = 3;
    pub const UP: u32 = 4;
    pub const DOWN: u32 = 5;
    pub const LEFT: u32 = 6;
    pub const RIGHT: u32 = 7;
    pub const A: u32 = 8;
    pub const X: u32 = 9;
    pub const L: u32 = 10;
    pub const R: u32 = 11;
    pub const L2: u32 = 12;
    pub const R2: u32 = 13;
    pub const L3: u32 = 14;
    pub const R3: u32 = 15;
}

const MEMORY_SAVE_RAM: c_uint = 0;

pub struct Session {
    core: Core,
    info: CoreInfo,
    /// Kept alive while the game is loaded (cores may keep pointers into it).
    _rom: Option<Vec<u8>>,
    _rom_path: CString,
    /// Thread-bound: the callbacks find their state in a thread-local.
    _not_send: PhantomData<*const ()>,
}

impl Session {
    /// Starts `core` with the game at `rom`. `system_dir` holds BIOS files,
    /// `save_dir` is where cores that write their own files may put them.
    /// `variables` override core options (`key`, `value`).
    pub fn open(
        core_path: &Path,
        rom: &Path,
        system_dir: &Path,
        save_dir: &Path,
        variables: &[(String, String)],
    ) -> Result<Session> {
        let core = Core::open(core_path)?;
        // SAFETY: plain call into the loaded core.
        if unsafe { (core.api.api_version)() } != 1 {
            return Err(Error::ApiVersion);
        }
        let info = core.system_info();
        let busy = STATE.with(|s| s.borrow().is_some());
        if busy {
            return Err(Error::Busy);
        }
        let cstring = |p: &Path| CString::new(p.to_string_lossy().as_bytes()).unwrap_or_default();
        STATE.with(|s| {
            *s.borrow_mut() = Some(HostState {
                pixel_format: PixelFormat::Rgb1555,
                frame: Vec::new(),
                width: 0,
                height: 0,
                audio: Vec::with_capacity(4096),
                buttons: 0,
                system_dir: cstring(system_dir),
                save_dir: cstring(save_dir),
                defaults: HashMap::new(),
                overrides: variables
                    .iter()
                    .filter_map(|(k, v)| Some((k.clone(), CString::new(v.as_str()).ok()?)))
                    .collect(),
                av: RetroSystemAvInfo::default(),
            })
        });

        // SAFETY: callbacks are `extern "C"` functions of this crate with the
        // signatures libretro defines; the core is initialised once.
        unsafe {
            (core.api.set_environment)(environment);
            (core.api.init)();
            (core.api.set_video_refresh)(video_refresh);
            (core.api.set_audio_sample)(audio_sample);
            (core.api.set_audio_sample_batch)(audio_sample_batch);
            (core.api.set_input_poll)(input_poll);
            (core.api.set_input_state)(input_state);
        }

        let rom_path = cstring(rom);
        let data = if info.need_fullpath {
            None
        } else {
            Some(std::fs::read(rom)?)
        };
        let game = RetroGameInfo {
            path: rom_path.as_ptr(),
            data: data
                .as_ref()
                .map_or(std::ptr::null(), |d| d.as_ptr().cast()),
            size: data.as_ref().map_or(0, Vec::len),
            meta: std::ptr::null(),
        };
        // SAFETY: `game` points into `rom_path` and `data`, which the session keeps.
        let loaded = unsafe { (core.api.load_game)(&game) };
        if !loaded {
            // SAFETY: undo retro_init before the library is unloaded.
            unsafe { (core.api.deinit)() };
            STATE.with(|s| *s.borrow_mut() = None);
            return Err(Error::LoadGame);
        }
        let mut av = RetroSystemAvInfo::default();
        // SAFETY: the core fills a struct we own, after the game is loaded.
        unsafe {
            (core.api.get_system_av_info)(&mut av);
            (core.api.set_controller_port_device)(0, 1); // RETRO_DEVICE_JOYPAD
        }
        STATE.with(|s| {
            if let Some(state) = s.borrow_mut().as_mut() {
                state.av = av;
            }
        });
        Ok(Session {
            core,
            info,
            _rom: data,
            _rom_path: rom_path,
            _not_send: PhantomData,
        })
    }

    pub fn info(&self) -> &CoreInfo {
        &self.info
    }

    pub fn av_info(&self) -> AvInfo {
        STATE.with(|s| {
            let state = s.borrow();
            let av = state.as_ref().map(|s| s.av).unwrap_or_default();
            let geometry = av.geometry;
            AvInfo {
                width: geometry.base_width,
                height: geometry.base_height,
                aspect_ratio: if geometry.aspect_ratio > 0.0 {
                    geometry.aspect_ratio
                } else if geometry.base_height > 0 {
                    geometry.base_width as f32 / geometry.base_height as f32
                } else {
                    4.0 / 3.0
                },
                fps: if av.timing.fps > 0.0 {
                    av.timing.fps
                } else {
                    60.0
                },
                sample_rate: if av.timing.sample_rate > 0.0 {
                    av.timing.sample_rate
                } else {
                    44_100.0
                },
            }
        })
    }

    /// Runs one frame with the given buttons held (bit n = [`button`] id n).
    pub fn run(&mut self, buttons: u32) {
        STATE.with(|s| {
            if let Some(state) = s.borrow_mut().as_mut() {
                state.buttons = buttons;
            }
        });
        // SAFETY: the game is loaded; callbacks only touch the thread-local state.
        unsafe { (self.core.api.run)() };
    }

    /// The last frame as RGBA, with its size.
    pub fn with_frame<T>(&self, f: impl FnOnce(u32, u32, &[u8]) -> T) -> T {
        STATE.with(|s| {
            let state = s.borrow();
            match state.as_ref() {
                Some(state) => f(state.width, state.height, &state.frame),
                None => f(0, 0, &[]),
            }
        })
    }

    /// Audio since the last call: interleaved stereo at [`AvInfo::sample_rate`].
    pub fn take_audio(&mut self) -> Vec<i16> {
        STATE.with(|s| {
            s.borrow_mut()
                .as_mut()
                .map(|state| std::mem::take(&mut state.audio))
                .unwrap_or_default()
        })
    }

    /// The battery save (RetroArch's `.srm`), if the game has one.
    pub fn save_ram(&self) -> Option<Vec<u8>> {
        // SAFETY: the core returns a pointer to its own memory of the given size,
        // valid until the next retro_run; we copy it at once.
        unsafe {
            let size = (self.core.api.get_memory_size)(MEMORY_SAVE_RAM);
            let data = (self.core.api.get_memory_data)(MEMORY_SAVE_RAM);
            if size == 0 || data.is_null() {
                return None;
            }
            Some(std::slice::from_raw_parts(data.cast::<u8>(), size).to_vec())
        }
    }

    /// Restores a battery save. Call right after [`Session::open`].
    pub fn load_save_ram(&mut self, bytes: &[u8]) -> bool {
        // SAFETY: we write at most `size` bytes into the core's save memory.
        unsafe {
            let size = (self.core.api.get_memory_size)(MEMORY_SAVE_RAM);
            let data = (self.core.api.get_memory_data)(MEMORY_SAVE_RAM);
            if size == 0 || data.is_null() {
                return false;
            }
            let count = size.min(bytes.len());
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), data.cast::<u8>(), count);
            true
        }
    }

    pub fn serialize(&self) -> Result<Vec<u8>> {
        // SAFETY: the buffer has exactly the size the core asked for.
        unsafe {
            let size = (self.core.api.serialize_size)();
            if size == 0 {
                return Err(Error::Serialize);
            }
            let mut buffer = vec![0u8; size];
            if (self.core.api.serialize)(buffer.as_mut_ptr().cast(), size) {
                Ok(buffer)
            } else {
                Err(Error::Serialize)
            }
        }
    }

    pub fn unserialize(&mut self, state: &[u8]) -> Result<()> {
        // SAFETY: the core reads `state.len()` bytes from our buffer.
        let ok = unsafe { (self.core.api.unserialize)(state.as_ptr().cast(), state.len()) };
        if ok { Ok(()) } else { Err(Error::Unserialize) }
    }

    pub fn reset(&mut self) {
        // SAFETY: plain call into the loaded core.
        unsafe { (self.core.api.reset)() };
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        // SAFETY: the game was loaded and the core initialised in `open`.
        unsafe {
            (self.core.api.unload_game)();
            (self.core.api.deinit)();
        }
        STATE.with(|s| *s.borrow_mut() = None);
    }
}

// ---- Callbacks -----------------------------------------------------------------

#[derive(Clone, Copy, PartialEq)]
enum PixelFormat {
    Rgb1555,
    Xrgb8888,
    Rgb565,
}

struct HostState {
    pixel_format: PixelFormat,
    frame: Vec<u8>,
    width: u32,
    height: u32,
    audio: Vec<i16>,
    buttons: u32,
    system_dir: CString,
    save_dir: CString,
    /// Defaults from RETRO_ENVIRONMENT_SET_VARIABLES.
    defaults: HashMap<String, CString>,
    overrides: HashMap<String, CString>,
    av: RetroSystemAvInfo,
}

thread_local! {
    static STATE: RefCell<Option<HostState>> = const { RefCell::new(None) };
}

fn with_state<T>(f: impl FnOnce(&mut HostState) -> T) -> Option<T> {
    STATE.with(|s| s.try_borrow_mut().ok()?.as_mut().map(f))
}

const EXPERIMENTAL: c_uint = 0x10000;

mod env {
    use std::ffi::c_uint;
    pub const SET_ROTATION: c_uint = 1;
    pub const GET_OVERSCAN: c_uint = 2;
    pub const GET_CAN_DUPE: c_uint = 3;
    pub const SET_MESSAGE: c_uint = 6;
    pub const SET_PERFORMANCE_LEVEL: c_uint = 8;
    pub const GET_SYSTEM_DIRECTORY: c_uint = 9;
    pub const SET_PIXEL_FORMAT: c_uint = 10;
    pub const SET_INPUT_DESCRIPTORS: c_uint = 11;
    pub const GET_VARIABLE: c_uint = 15;
    pub const SET_VARIABLES: c_uint = 16;
    pub const GET_VARIABLE_UPDATE: c_uint = 17;
    pub const SET_SUPPORT_NO_GAME: c_uint = 18;
    pub const GET_SAVE_DIRECTORY: c_uint = 31;
    pub const SET_SYSTEM_AV_INFO: c_uint = 32;
    pub const SET_SUBSYSTEM_INFO: c_uint = 34;
    pub const SET_CONTROLLER_INFO: c_uint = 35;
    pub const SET_MEMORY_MAPS: c_uint = 36;
    pub const SET_GEOMETRY: c_uint = 37;
    pub const GET_LANGUAGE: c_uint = 39;
    pub const SET_SERIALIZATION_QUIRKS: c_uint = 44;
    pub const GET_AUDIO_VIDEO_ENABLE: c_uint = 47;
    pub const GET_INPUT_BITMASKS: c_uint = 51;
}

unsafe extern "C" fn environment(cmd: c_uint, data: *mut c_void) -> bool {
    let cmd = cmd & !EXPERIMENTAL;
    let needs_data = !matches!(
        cmd,
        env::SET_SUPPORT_NO_GAME | env::GET_INPUT_BITMASKS | env::SET_PERFORMANCE_LEVEL
    );
    if needs_data && data.is_null() {
        return matches!(cmd, env::GET_VARIABLE_UPDATE);
    }
    // SAFETY (whole match): `data` points to the type the libretro API defines for `cmd`.
    unsafe {
        match cmd {
            env::GET_CAN_DUPE => {
                *data.cast::<bool>() = true;
                true
            }
            env::GET_OVERSCAN => {
                *data.cast::<bool>() = false;
                true
            }
            env::SET_ROTATION => false,
            env::SET_MESSAGE
            | env::SET_PERFORMANCE_LEVEL
            | env::SET_INPUT_DESCRIPTORS
            | env::SET_SUPPORT_NO_GAME
            | env::SET_SUBSYSTEM_INFO
            | env::SET_CONTROLLER_INFO
            | env::SET_MEMORY_MAPS
            | env::SET_SERIALIZATION_QUIRKS
            | env::GET_INPUT_BITMASKS => true,
            env::GET_SYSTEM_DIRECTORY => with_state(|s| {
                *data.cast::<*const c_char>() = s.system_dir.as_ptr();
            })
            .is_some(),
            env::GET_SAVE_DIRECTORY => with_state(|s| {
                *data.cast::<*const c_char>() = s.save_dir.as_ptr();
            })
            .is_some(),
            env::SET_PIXEL_FORMAT => {
                let format = match *data.cast::<c_uint>() {
                    0 => PixelFormat::Rgb1555,
                    1 => PixelFormat::Xrgb8888,
                    2 => PixelFormat::Rgb565,
                    _ => return false,
                };
                with_state(|s| s.pixel_format = format).is_some()
            }
            env::SET_VARIABLES => {
                let mut variable = data.cast::<RetroVariable>();
                with_state(|s| {
                    while !(*variable).key.is_null() {
                        let key = c_text((*variable).key);
                        let value = c_text((*variable).value);
                        // "Description; first|second|third": the first is the default.
                        let default = value
                            .split_once("; ")
                            .map(|(_, options)| options)
                            .unwrap_or(&value)
                            .split('|')
                            .next()
                            .unwrap_or_default()
                            .to_string();
                        if let Ok(default) = CString::new(default) {
                            s.defaults.insert(key, default);
                        }
                        variable = variable.add(1);
                    }
                })
                .is_some()
            }
            env::GET_VARIABLE => {
                let variable = data.cast::<RetroVariable>();
                if (*variable).key.is_null() {
                    return false;
                }
                let key = c_text((*variable).key);
                with_state(
                    |s| match s.overrides.get(&key).or_else(|| s.defaults.get(&key)) {
                        Some(value) => {
                            (*variable).value = value.as_ptr();
                            true
                        }
                        None => {
                            (*variable).value = std::ptr::null();
                            false
                        }
                    },
                )
                .unwrap_or(false)
            }
            env::GET_VARIABLE_UPDATE => {
                *data.cast::<bool>() = false;
                true
            }
            env::SET_SYSTEM_AV_INFO => {
                let av = *data.cast::<RetroSystemAvInfo>();
                with_state(|s| s.av = av).is_some()
            }
            env::SET_GEOMETRY => {
                let geometry = *data.cast::<RetroGameGeometry>();
                with_state(|s| s.av.geometry = geometry).is_some()
            }
            env::GET_LANGUAGE => {
                *data.cast::<c_uint>() = 0; // English
                true
            }
            env::GET_AUDIO_VIDEO_ENABLE => {
                *data.cast::<i32>() = 0b11;
                true
            }
            // Hardware rendering, core options v1/v2, logging, disk control …:
            // answering "no" makes cores fall back to what this frontend supports.
            _ => false,
        }
    }
}

#[allow(clippy::chunks_exact_to_as_chunks)] // the remainder-free form reads the same here
unsafe extern "C" fn video_refresh(
    data: *const c_void,
    width: c_uint,
    height: c_uint,
    pitch: usize,
) {
    if data.is_null() || width == 0 || height == 0 {
        return; // a duplicated frame: keep the last one
    }
    with_state(|s| {
        let (w, h) = (width as usize, height as usize);
        s.width = width;
        s.height = height;
        s.frame.resize(w * h * 4, 0);
        let bytes_per_pixel = if s.pixel_format == PixelFormat::Xrgb8888 {
            4
        } else {
            2
        };
        for y in 0..h {
            // SAFETY: the core hands us `height` rows of `pitch` bytes each.
            let row = unsafe {
                std::slice::from_raw_parts(data.cast::<u8>().add(y * pitch), w * bytes_per_pixel)
            };
            let out = &mut s.frame[y * w * 4..(y + 1) * w * 4];
            match s.pixel_format {
                PixelFormat::Xrgb8888 => {
                    for (o, i) in out.chunks_exact_mut(4).zip(row.chunks_exact(4)) {
                        o[0] = i[2];
                        o[1] = i[1];
                        o[2] = i[0];
                        o[3] = 255;
                    }
                }
                PixelFormat::Rgb565 => {
                    for (o, i) in out.chunks_exact_mut(4).zip(row.chunks_exact(2)) {
                        let v = u16::from_le_bytes([i[0], i[1]]);
                        let (r, g, b) = ((v >> 11) & 0x1f, (v >> 5) & 0x3f, v & 0x1f);
                        o[0] = ((r << 3) | (r >> 2)) as u8;
                        o[1] = ((g << 2) | (g >> 4)) as u8;
                        o[2] = ((b << 3) | (b >> 2)) as u8;
                        o[3] = 255;
                    }
                }
                PixelFormat::Rgb1555 => {
                    for (o, i) in out.chunks_exact_mut(4).zip(row.chunks_exact(2)) {
                        let v = u16::from_le_bytes([i[0], i[1]]);
                        let (r, g, b) = ((v >> 10) & 0x1f, (v >> 5) & 0x1f, v & 0x1f);
                        o[0] = ((r << 3) | (r >> 2)) as u8;
                        o[1] = ((g << 3) | (g >> 2)) as u8;
                        o[2] = ((b << 3) | (b >> 2)) as u8;
                        o[3] = 255;
                    }
                }
            }
        }
    });
}

unsafe extern "C" fn audio_sample(left: i16, right: i16) {
    with_state(|s| s.audio.extend_from_slice(&[left, right]));
}

unsafe extern "C" fn audio_sample_batch(data: *const i16, frames: usize) -> usize {
    if data.is_null() {
        return 0;
    }
    // SAFETY: the core passes `frames` stereo frames.
    let samples = unsafe { std::slice::from_raw_parts(data, frames * 2) };
    with_state(|s| s.audio.extend_from_slice(samples));
    frames
}

unsafe extern "C" fn input_poll() {}

const DEVICE_JOYPAD: c_uint = 1;
const JOYPAD_MASK: c_uint = 256;

unsafe extern "C" fn input_state(port: c_uint, device: c_uint, _index: c_uint, id: c_uint) -> i16 {
    if port != 0 || (device & 0xff) != DEVICE_JOYPAD {
        return 0;
    }
    with_state(|s| {
        if id == JOYPAD_MASK {
            (s.buttons & 0xffff) as i16
        } else if id < 16 {
            ((s.buttons >> id) & 1) as i16
        } else {
            0
        }
    })
    .unwrap_or(0)
}
