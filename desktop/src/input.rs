//! Controllers (gilrs) and keyboard, turned into libretro buttons for games and
//! navigation events for the menus. On the Steam Deck and Steam Frame, Steam
//! Input shows the built-in controls as an Xbox pad, so they arrive here too.

use std::time::{Duration, Instant};

use eframe::egui::{self, Key};
use gameshelf_core::button;
use gilrs::{Axis, Button, Gilrs};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Nav {
    Up,
    Down,
    Left,
    Right,
    /// Bottom face button (Xbox A, Steam Deck A), Enter.
    Accept,
    /// Right face button (Xbox B), Escape.
    Back,
    /// Shoulder buttons: switch tabs.
    Prev,
    Next,
    /// Start, Y: secondary action (download, settings).
    Action,
    /// Guide button or Select + Start: pause menu in games.
    Pause,
}

const REPEAT_DELAY: Duration = Duration::from_millis(380);
const REPEAT_EVERY: Duration = Duration::from_millis(110);

pub struct Input {
    gilrs: Option<Gilrs>,
    previous: u32,
    guide: bool,
    previous_guide: bool,
    held_direction: Option<(Nav, Instant, Instant)>,
}

/// Gamepad button → libretro button, in RetroArch's positional layout:
/// the bottom face button is B, the right one A.
const PAD: &[(Button, u32)] = &[
    (Button::South, button::B),
    (Button::East, button::A),
    (Button::West, button::Y),
    (Button::North, button::X),
    (Button::LeftTrigger, button::L),
    (Button::RightTrigger, button::R),
    (Button::LeftTrigger2, button::L2),
    (Button::RightTrigger2, button::R2),
    (Button::LeftThumb, button::L3),
    (Button::RightThumb, button::R3),
    (Button::Select, button::SELECT),
    (Button::Start, button::START),
    (Button::DPadUp, button::UP),
    (Button::DPadDown, button::DOWN),
    (Button::DPadLeft, button::LEFT),
    (Button::DPadRight, button::RIGHT),
];

/// Keyboard for games: arrows, X = A, Z = B, S = X, A = Y, Q / W = L / R,
/// Enter = Start, Backspace = Select.
const KEYS: &[(Key, u32)] = &[
    (Key::ArrowUp, button::UP),
    (Key::ArrowDown, button::DOWN),
    (Key::ArrowLeft, button::LEFT),
    (Key::ArrowRight, button::RIGHT),
    (Key::X, button::A),
    (Key::Z, button::B),
    (Key::S, button::X),
    (Key::A, button::Y),
    (Key::Q, button::L),
    (Key::W, button::R),
    (Key::Enter, button::START),
    (Key::Backspace, button::SELECT),
];

impl Input {
    pub fn new() -> Self {
        Input {
            gilrs: Gilrs::new().ok(),
            previous: 0,
            guide: false,
            previous_guide: false,
            held_direction: None,
        }
    }

    /// Names of the connected controllers.
    pub fn controllers(&self) -> Vec<String> {
        self.gilrs
            .as_ref()
            .map(|g| g.gamepads().map(|(_, p)| p.name().to_string()).collect())
            .unwrap_or_default()
    }

    /// The buttons held on all controllers, as libretro bits.
    fn pad_bits(&mut self) -> u32 {
        let Some(gilrs) = self.gilrs.as_mut() else {
            return 0;
        };
        while gilrs.next_event().is_some() {}
        let mut bits = 0;
        self.guide = false;
        for (_, pad) in gilrs.gamepads() {
            for (b, bit) in PAD {
                if pad.is_pressed(*b) {
                    bits |= bit;
                }
            }
            if pad.is_pressed(Button::Mode) {
                self.guide = true;
            }
            let x = pad.value(Axis::LeftStickX);
            let y = pad.value(Axis::LeftStickY);
            if x < -0.5 {
                bits |= button::LEFT;
            }
            if x > 0.5 {
                bits |= button::RIGHT;
            }
            if y > 0.5 {
                bits |= button::UP;
            }
            if y < -0.5 {
                bits |= button::DOWN;
            }
        }
        bits
    }

    /// Buttons for a running game: controllers plus keyboard. Returns the bits
    /// and whether the pause menu was asked for.
    pub fn game(&mut self, ctx: &egui::Context) -> (u32, bool) {
        let mut bits = self.pad_bits();
        let mut pause = false;
        ctx.input(|i| {
            for (key, bit) in KEYS {
                if i.key_down(*key) {
                    bits |= bit;
                }
            }
            pause |= i.key_pressed(Key::Escape) || i.key_pressed(Key::F1);
        });
        let combo = button::SELECT | button::START;
        pause |= bits & combo == combo && self.previous & combo != combo;
        pause |= self.guide && !self.previous_guide;
        self.previous = bits;
        self.previous_guide = self.guide;
        if pause {
            bits &= !combo;
        }
        (bits, pause)
    }

    /// Menu navigation events for this frame, with key repeat for the D-pad.
    pub fn menu(&mut self, ctx: &egui::Context) -> Vec<Nav> {
        let bits = self.pad_bits();
        let mut events = Vec::new();
        let pressed = |bit: u32| bits & bit != 0 && self.previous & bit == 0;
        // Bits here are libretro bits: B is the bottom face button.
        if pressed(button::B) {
            events.push(Nav::Accept);
        }
        if pressed(button::A) {
            events.push(Nav::Back);
        }
        if pressed(button::L) || pressed(button::L2) {
            events.push(Nav::Prev);
        }
        if pressed(button::R) || pressed(button::R2) {
            events.push(Nav::Next);
        }
        if pressed(button::START) || pressed(button::Y) || pressed(button::X) {
            events.push(Nav::Action);
        }
        if self.guide && !self.previous_guide {
            events.push(Nav::Pause);
        }
        let direction = [
            (button::UP, Nav::Up),
            (button::DOWN, Nav::Down),
            (button::LEFT, Nav::Left),
            (button::RIGHT, Nav::Right),
        ]
        .into_iter()
        .find(|(bit, _)| bits & bit != 0)
        .map(|(_, nav)| nav);
        let now = Instant::now();
        match (direction, self.held_direction) {
            (Some(nav), Some((held, since, last))) if nav == held => {
                if now - since > REPEAT_DELAY && now - last > REPEAT_EVERY {
                    events.push(nav);
                    self.held_direction = Some((nav, since, now));
                }
            }
            (Some(nav), _) => {
                events.push(nav);
                self.held_direction = Some((nav, now, now));
            }
            (None, _) => self.held_direction = None,
        }
        if self.held_direction.is_some() {
            ctx.request_repaint_after(REPEAT_EVERY);
        }
        self.previous = bits;
        self.previous_guide = self.guide;

        if !ctx.egui_wants_keyboard_input() {
            ctx.input(|i| {
                let keys = [
                    (Key::ArrowUp, Nav::Up),
                    (Key::ArrowDown, Nav::Down),
                    (Key::ArrowLeft, Nav::Left),
                    (Key::ArrowRight, Nav::Right),
                    (Key::Enter, Nav::Accept),
                    (Key::Space, Nav::Accept),
                    (Key::Escape, Nav::Back),
                    (Key::Backspace, Nav::Back),
                    (Key::Q, Nav::Prev),
                    (Key::E, Nav::Next),
                    (Key::F, Nav::Action),
                ];
                for (key, nav) in keys {
                    if i.key_pressed(key) {
                        events.push(nav);
                    }
                }
            });
        } else {
            ctx.input(|i| {
                if i.key_pressed(Key::Escape) {
                    events.push(Nav::Back);
                }
            });
        }
        events
    }

    /// True while any controller is connected: keep polling every frame.
    pub fn active(&self) -> bool {
        self.gilrs
            .as_ref()
            .is_some_and(|g| g.gamepads().next().is_some())
    }
}
