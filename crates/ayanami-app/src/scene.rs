//! Shared types of the game screens (menu, gameplay, results).

use ayanami_core::gameplay::LANES;
use ayanami_core::Settings;

use crate::assets::Assets;
use crate::audio::Audio;
use crate::font::{Align, Font};
use crate::gfx::Gfx;
use crate::input::LaneInput;
use crate::sprites::Resources;

/// Everything a screen needs from the application.
pub struct Ctx<'a> {
    pub gfx: &'a mut Gfx,
    pub audio: &'a mut Audio,
    pub assets: &'a Assets,
    pub res: &'a mut Resources,
    pub settings: &'a mut Settings,
    pub font: &'a Font,
    pub input: &'a mut LaneInput,
    /// Draw the on-screen lanes and hints for touch screens.
    pub touch_ui: bool,
}

/// Keyboard / controller navigation of menus.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Nav {
    Up,
    Down,
    Left,
    Right,
    Accept,
    Back,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PointerPhase {
    Down,
    Move,
    Up,
}

/// Input events for the user interface, in virtual screen coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum UiEvent {
    Nav(Nav),
    Pointer { phase: PointerPhase, id: u64, x: f32, y: f32 },
    /// The window lost focus or the app went to the background.
    Blur,
}

/// Summary of a finished (or failed) song.
#[derive(Debug, Clone, PartialEq)]
pub struct ResultsData {
    pub song: String,
    pub difficulty: String,
    pub score: i32,
    pub misses: u32,
    /// Accuracy in `0.0..=1.0`.
    pub accuracy: f64,
    pub rating_name: String,
    pub full_combo: String,
    /// Hits per rating: sick, good, bad, shit.
    pub hits: [u32; 4],
    pub died: bool,
    pub botplay: bool,
}

/// What the application should do after an update.
#[derive(Debug, Clone, PartialEq)]
pub enum Transition {
    None,
    Menu,
    Play { song: String, difficulty: String },
    Results(ResultsData),
    Quit,
}

pub trait Scene {
    /// Handles an input event.
    fn event(&mut self, _ctx: &mut Ctx, _ev: &UiEvent) -> Transition {
        Transition::None
    }

    /// Whether a pointer press at this virtual position belongs to the user
    /// interface of the screen rather than to the lane input.
    fn owns_pointer(&self, _x: f32, _y: f32) -> bool {
        true
    }

    /// Whether touches that the screen does not own act as lane presses.
    fn wants_lane_input(&self) -> bool {
        false
    }

    fn update(&mut self, ctx: &mut Ctx, dt: f32) -> Transition;

    fn draw(&mut self, ctx: &mut Ctx);
}

/// A rectangular button.
#[derive(Debug, Clone)]
pub struct Button {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub label: String,
}

impl Button {
    pub fn new(x: f32, y: f32, w: f32, h: f32, label: impl Into<String>) -> Button {
        Button { x, y, w, h, label: label.into() }
    }

    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.w && py >= self.y && py <= self.y + self.h
    }

    pub fn draw(&self, gfx: &mut Gfx, font: &Font, selected: bool) {
        let (fill, text) = if selected { ([1.0, 1.0, 1.0, 0.92], [0.05, 0.05, 0.1, 1.0]) } else { ([0.0, 0.0, 0.0, 0.62], [1.0, 1.0, 1.0, 1.0]) };
        gfx.rect(self.x - 3.0, self.y - 3.0, self.w + 6.0, self.h + 6.0, [1.0, 1.0, 1.0, if selected { 1.0 } else { 0.35 }]);
        gfx.rect(self.x, self.y, self.w, self.h, fill);
        let size = (self.h * 0.5).min(36.0);
        font.draw(gfx, &self.label, self.x + self.w / 2.0, self.y + (self.h - font.line_height(size)) / 2.0, size, text, Align::Center);
    }
}

/// The four lane names, left to right.
pub const LANE_NAMES: [&str; LANES] = ["LEFT", "DOWN", "UP", "RIGHT"];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn button_hit_test_includes_edges_only() {
        let b = Button::new(10.0, 20.0, 100.0, 50.0, "x");
        assert!(b.contains(10.0, 20.0) && b.contains(110.0, 70.0) && b.contains(60.0, 45.0));
        assert!(!b.contains(9.9, 45.0) && !b.contains(60.0, 70.1));
    }
}
