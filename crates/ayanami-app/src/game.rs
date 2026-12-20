//! The platform-independent application: owns the renderer, audio, assets and
//! the active screen. The window layer (`window.rs`) and the headless renderer
//! both drive it through the same few methods.

use std::collections::HashSet;
use std::path::PathBuf;

use ayanami_core::Settings;

use crate::assets::Assets;
use crate::audio::Audio;
use crate::font::Font;
use crate::gfx::{Gfx, Viewport, VIRTUAL_W};
use crate::input::LaneInput;
use crate::menu::MenuScene;
use crate::play::PlayScene;
use crate::results::ResultsScene;
use crate::scene::{Ctx, Nav, PointerPhase, Scene, Transition, UiEvent};
use crate::sprites::Resources;

/// Builds a [`Ctx`] borrowing the fields of a `Game` (the scene stays borrowable).
macro_rules! ctx {
    ($g:expr) => {
        Ctx {
            gfx: &mut $g.gfx,
            audio: &mut $g.audio,
            assets: &$g.assets,
            res: &mut $g.res,
            settings: &mut $g.settings,
            font: &$g.font,
            input: &mut $g.input,
            touch_ui: $g.touch_ui,
        }
    };
}

pub struct Game {
    pub gfx: Gfx,
    audio: Audio,
    assets: Assets,
    res: Resources,
    settings: Settings,
    settings_path: Option<PathBuf>,
    font: Font,
    input: LaneInput,
    scene: Box<dyn Scene>,
    /// Pointer ids that currently act as lane touches.
    lane_touches: HashSet<u64>,
    window: (f32, f32),
    pub touch_ui: bool,
    pub quit: bool,
}

/// Loads the settings file, falling back to defaults.
pub fn load_settings(path: Option<&PathBuf>) -> Settings {
    path.and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|text| match Settings::from_json(&text) {
            Ok(s) => Some(s),
            Err(e) => {
                log::warn!("ignoring unreadable settings file: {e}");
                None
            }
        })
        .unwrap_or_default()
}

impl Game {
    pub fn new(
        mut gfx: Gfx,
        assets: Assets,
        settings: Settings,
        settings_path: Option<PathBuf>,
        touch_ui: bool,
    ) -> Result<Game, String> {
        let font_bytes = assets.read("fonts/vcr.ttf").ok_or("fonts/vcr.ttf not found in the assets")?;
        let font = Font::new(&mut gfx, &font_bytes)?;
        let mut audio = Audio::new();
        let mut res = Resources::new();
        let mut settings = settings;
        let mut input = LaneInput::new();
        let scene: Box<dyn Scene> = {
            let mut ctx = Ctx {
                gfx: &mut gfx,
                audio: &mut audio,
                assets: &assets,
                res: &mut res,
                settings: &mut settings,
                font: &font,
                input: &mut input,
                touch_ui,
            };
            Box::new(MenuScene::new(&mut ctx))
        };
        Ok(Game {
            gfx,
            audio,
            assets,
            res,
            settings,
            settings_path,
            font,
            input,
            scene,
            lane_touches: HashSet::new(),
            window: (VIRTUAL_W, crate::gfx::VIRTUAL_H),
            touch_ui,
            quit: false,
        })
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        self.window = (width.max(1) as f32, height.max(1) as f32);
    }

    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    fn save_settings(&self) {
        let Some(path) = &self.settings_path else { return };
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Err(e) = std::fs::write(path, self.settings.to_json()) {
            log::warn!("could not save settings: {e}");
        }
    }

    /// Handles a pointer event given in window pixels.
    pub fn pointer(&mut self, phase: PointerPhase, id: u64, px: f32, py: f32) {
        let vp = Viewport::fit(self.window.0, self.window.1);
        let (x, y) = vp.to_virtual(px, py);
        let lane_x = (x / VIRTUAL_W).clamp(0.0, 1.0);
        match phase {
            PointerPhase::Down => {
                if self.scene.wants_lane_input() && !self.scene.owns_pointer(x, y) {
                    self.lane_touches.insert(id);
                    self.input.touch_start(id, lane_x);
                    return;
                }
            }
            PointerPhase::Move => {
                if self.lane_touches.contains(&id) {
                    self.input.touch_move(id, lane_x);
                    return;
                }
            }
            PointerPhase::Up => {
                if self.lane_touches.remove(&id) {
                    self.input.touch_end(id);
                    return;
                }
            }
        }
        self.ui_event(UiEvent::Pointer { phase, id, x, y });
    }

    /// Lane keys (A S W D and the arrow keys) pressed or released.
    pub fn lane_key(&mut self, lane: usize, down: bool) {
        if self.scene.wants_lane_input() {
            if down {
                self.input.key_down(lane);
            } else {
                self.input.key_up(lane);
            }
        } else if down {
            const NAV: [Nav; 4] = [Nav::Left, Nav::Down, Nav::Up, Nav::Right];
            self.ui_event(UiEvent::Nav(NAV[lane]));
        }
    }

    pub fn ui_event(&mut self, ev: UiEvent) {
        if matches!(ev, UiEvent::Blur) {
            self.input.release_all();
            self.lane_touches.clear();
        }
        let t = {
            let mut ctx = ctx!(self);
            self.scene.event(&mut ctx, &ev)
        };
        self.apply(t);
    }

    fn apply(&mut self, transition: Transition) {
        if transition == Transition::None {
            return;
        }
        self.input.release_all();
        self.lane_touches.clear();
        let next: Option<Box<dyn Scene>> = {
            let mut ctx = ctx!(self);
            match transition {
                Transition::None => None,
                Transition::Quit => {
                    self.quit = true;
                    None
                }
                Transition::Menu => Some(Box::new(MenuScene::new(&mut ctx))),
                Transition::Results(data) => Some(Box::new(ResultsScene::new(data))),
                Transition::Play { song, difficulty } => match PlayScene::new(&mut ctx, &song, &difficulty) {
                    Ok(scene) => Some(Box::new(scene)),
                    Err(e) => {
                        log::error!("could not start '{song}': {e}");
                        Some(Box::new(MenuScene::new(&mut ctx)))
                    }
                },
            }
        };
        self.save_settings();
        if let Some(scene) = next {
            self.scene = scene;
        }
    }

    /// Advances the game by `dt` seconds and queues the frame for drawing.
    pub fn frame(&mut self, dt: f32) {
        let t = {
            let mut ctx = ctx!(self);
            self.scene.update(&mut ctx, dt)
        };
        self.apply(t);
        let mut ctx = ctx!(self);
        self.scene.draw(&mut ctx);
    }

    /// Switches to a song directly (used by the screenshot tool).
    pub fn start_song(&mut self, song: &str, difficulty: &str) {
        self.apply(Transition::Play { song: song.to_string(), difficulty: difficulty.to_string() });
    }

    pub fn set_botplay(&mut self, on: bool) {
        self.settings.gameplay.botplay = on;
    }
}
