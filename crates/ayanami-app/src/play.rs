//! The gameplay screen: stage, characters, note field, HUD and pause menu.
//!
//! All rules live in `ayanami-core`. This file feeds it the song clock and the
//! input, and turns the [`GameEvent`]s it reports into animations, sounds and
//! pop-ups. It is the port of the presentation half of `PlayState.hx`.

use std::rc::Rc;

use ayanami_core::chart::Song;
use ayanami_core::conductor::{BeatEvent, BeatTracker};
use ayanami_core::gameplay::{GameEvent, Lane, Note, PlayField, StrumAnim, LANES};
use ayanami_core::paths::{chart_path, format_to_song_path, inst_path, voices_path};
use ayanami_core::stage::StageFile;
use kira::sound::static_sound::StaticSoundData;

use crate::audio::Audio;
use crate::font::Align;
use crate::gfx::{FrameDraw, Gfx, Palette, Quad, Sheet, VIRTUAL_H, VIRTUAL_W};
use crate::scene::{Button, Ctx, Nav, PointerPhase, ResultsData, Scene, Transition, UiEvent, LANE_NAMES};
use crate::sprites::{Cam, CharSprite};

/// Default arrow colours (`0xAARRGGBB`): outline, centre, shadow. Port of the
/// defaults of `ClientPrefs.data.arrowRGB`.
use crate::layout::Layout;

const ARROW_RGB: [[u32; 3]; LANES] = [
    [0xFFC24B99, 0xFFFFFFFF, 0xFF3C1F56],
    [0xFF00FFFF, 0xFFFFFFFF, 0xFF1542B7],
    [0xFF12FA05, 0xFFFFFFFF, 0xFF0A4447],
    [0xFFF9393F, 0xFFFFFFFF, 0xFF651038],
];
const NOTE_COLORS: [&str; LANES] = ["purple", "blue", "green", "red"];
const SING_ANIMS: [&str; LANES] = ["singLEFT", "singDOWN", "singUP", "singRIGHT"];
const NOTE_SCALE: f32 = 0.7;
#[cfg(test)]
const SWAG_WIDTH: f32 = 160.0 * 0.7;
const ANIM_FPS: f32 = 24.0;

/// Frames of the note skin atlas.
struct NoteFrames {
    sheet: Rc<Sheet>,
    still: [usize; LANES],
    pressed: [Vec<usize>; LANES],
    confirm: [Vec<usize>; LANES],
    note: [usize; LANES],
    hold: [usize; LANES],
    hold_end: [usize; LANES],
}

impl NoteFrames {
    fn load(sheet: Rc<Sheet>) -> Option<NoteFrames> {
        const DIRS: [&str; LANES] = ["LEFT", "DOWN", "UP", "RIGHT"];
        const LOWER: [&str; LANES] = ["left", "down", "up", "right"];
        let first = |prefix: String| sheet.atlas.frames_by_prefix(&prefix).first().copied();
        let all = |prefix: String| sheet.atlas.frames_by_prefix(&prefix);
        let mut f = NoteFrames {
            sheet: sheet.clone(),
            still: [0; LANES],
            pressed: Default::default(),
            confirm: Default::default(),
            note: [0; LANES],
            hold: [0; LANES],
            hold_end: [0; LANES],
        };
        for i in 0..LANES {
            f.still[i] = first(format!("arrow{}", DIRS[i]))?;
            f.pressed[i] = all(format!("{} press", LOWER[i]));
            f.confirm[i] = all(format!("{} confirm", LOWER[i]));
            f.note[i] = first(format!("{}0", NOTE_COLORS[i]))?;
            f.hold[i] = first(format!("{} hold piece", NOTE_COLORS[i]))?;
            f.hold_end[i] = first(format!("{} hold end", NOTE_COLORS[i]))?;
        }
        Some(f)
    }

    fn strum_frame(&self, lane: Lane, anim: StrumAnim, time: f32) -> usize {
        let frames = match anim {
            StrumAnim::Static => return self.still[lane],
            StrumAnim::Pressed => &self.pressed[lane],
            StrumAnim::Confirm => &self.confirm[lane],
        };
        if frames.is_empty() {
            return self.still[lane];
        }
        frames[((time * ANIM_FPS) as usize).min(frames.len() - 1)]
    }
}

/// A background layer of the stage.
struct Layer {
    sheet: Rc<Sheet>,
    x: f32,
    y: f32,
    scale: f32,
    scroll_factor: f32,
}

/// A rating or combo pop-up flying up and fading out.
struct Popup {
    sheet: Rc<Sheet>,
    frame: usize,
    x: f32,
    y: f32,
    vx: f32,
    vy: f32,
    ay: f32,
    scale: f32,
    age: f32,
    fade_delay: f32,
    fade_time: f32,
}

impl Popup {
    fn alpha(&self) -> f32 {
        if self.age < self.fade_delay {
            1.0
        } else {
            (1.0 - (self.age - self.fade_delay) / self.fade_time).clamp(0.0, 1.0)
        }
    }

    fn update(&mut self, dt: f32) {
        self.age += dt;
        self.vy += self.ay * dt;
        self.x += self.vx * dt;
        self.y += self.vy * dt;
    }

    fn dead(&self) -> bool {
        self.age > self.fade_delay + self.fade_time
    }
}

struct Splash {
    lane: Lane,
    player: bool,
    variant: usize,
    age: f32,
}

struct CountdownImage {
    sheet: Rc<Sheet>,
    age: f32,
    duration: f32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Playing,
    Paused,
    Done,
}

/// Where a lane's receptor is drawn.
fn strum_origin(layout: &Layout, settings: &ayanami_core::Settings, player: bool, lane: Lane) -> (f32, f32) {
    let y = if settings.down_scroll { layout.strum_y_down } else { layout.strum_y_up };
    let strum_line_x = if settings.middle_scroll { layout.strum_x_middle } else { layout.strum_x };
    let mut x = strum_line_x + layout.note_spacing * lane as f32 + 50.0 + if player { VIRTUAL_W / 2.0 } else { 0.0 };
    if settings.middle_scroll && !player {
        x += 310.0;
        if lane > 1 {
            x += VIRTUAL_W / 2.0 + 25.0;
        }
    }
    if player {
        (x + layout.player_offset_x, y + layout.player_offset_y)
    } else {
        (x + layout.opponent_offset_x, y + layout.opponent_offset_y)
    }
}

pub struct PlayScene {
    layout: Layout,
    song_name: String,
    difficulty: String,
    song: Song,
    field: PlayField,
    beats: BeatTracker,

    stage: StageFile,
    layers: Vec<Layer>,
    bf: CharSprite,
    dad: CharSprite,
    gf: Option<CharSprite>,
    gf_speed: i32,

    note_frames: Option<NoteFrames>,
    splash_sheet: Option<Rc<Sheet>>,
    health_bar: Option<Rc<Sheet>>,
    icon_bf: Option<Rc<Sheet>>,
    icon_dad: Option<Rc<Sheet>>,
    rating_images: Vec<(String, Rc<Sheet>)>,
    digit_images: Vec<Option<Rc<Sheet>>>,
    countdown_images: [Option<Rc<Sheet>>; 3],

    inst: Option<StaticSoundData>,
    voices: Vec<StaticSoundData>,
    duration_ms: f64,

    // Camera.
    cam_x: f32,
    cam_y: f32,
    cam_target: (f32, f32),
    zoom: f32,
    hud_zoom: f32,
    zooming: bool,

    // HUD state.
    icon_scale: [f32; 2],
    score_bop: f32,
    popups: Vec<Popup>,
    splashes: Vec<Splash>,
    countdown: Vec<CountdownImage>,
    rng: u32,

    phase: Phase,
    pause_selected: usize,
    pause_buttons: Vec<Button>,
    pause_button: Button,
    song_started: bool,
    finished_result: Option<ResultsData>,
}

impl PlayScene {
    /// Loads a song and everything it needs.
    pub fn new(ctx: &mut Ctx, song_name: &str, difficulty: &str) -> Result<PlayScene, String> {
        let chart = chart_path(song_name, difficulty);
        let raw = ctx
            .assets
            .read_string(&chart)
            .ok_or_else(|| format!("chart '{chart}' not found"))?;
        let song = Song::parse(&raw).map_err(|e| e.to_string())?;
        let song_path = format_to_song_path(song_name);

        let stage_name = song.stage_name(&song_path);
        let stage = ctx
            .assets
            .read_string(&format!("stages/{stage_name}.json"))
            .and_then(|s| StageFile::parse(&s).ok())
            .unwrap_or_default();
        let level = if stage.directory.is_empty() { None } else { Some(stage.directory.as_str()) };
        let assets = ctx.assets.with_level(level);

        // Audio.
        let inst_bytes = assets
            .read_audio(&inst_path(song_name))
            .ok_or_else(|| format!("instrumental of '{song_name}' not found"))?;
        let inst = Audio::decode(inst_bytes);
        let duration_ms = inst.as_ref().map_or(0.0, |d| d.duration().as_secs_f64() * 1000.0);
        let mut voices = Vec::new();
        if song.needs_voices {
            let split: Vec<_> = ["Player", "Opponent"]
                .iter()
                .filter_map(|p| assets.read_audio(&voices_path(song_name, Some(p))))
                .filter_map(Audio::decode)
                .collect();
            if split.is_empty() {
                if let Some(d) = assets.read_audio(&voices_path(song_name, None)).and_then(Audio::decode) {
                    voices.push(d);
                }
            } else {
                voices = split;
            }
        }

        // Rules.
        let field = PlayField::new(&song, ctx.settings);

        // Characters.
        let mut gf = if stage.hide_girlfriend {
            None
        } else {
            CharSprite::load(ctx.gfx, ctx.res, &assets, &song.gf_version, false, true)
        };
        let mut dad = CharSprite::load(ctx.gfx, ctx.res, &assets, &song.player2, false, false)
            .ok_or("opponent character could not be loaded")?;
        let mut bf = CharSprite::load(ctx.gfx, ctx.res, &assets, &song.player1, true, false)
            .ok_or("player character could not be loaded")?;
        bf.place(stage.boyfriend);
        dad.place(stage.opponent);
        if let Some(g) = gf.as_mut() {
            g.place(stage.girlfriend);
        }

        let layers = Self::load_stage_layers(ctx, &assets, &stage_name);

        let skin = song.arrow_skin.clone().filter(|s| !s.is_empty()).unwrap_or_else(|| "noteSkins/NOTE_assets".into());
        let note_frames = ctx
            .res
            .sheet(ctx.gfx, &assets, &skin)
            .and_then(NoteFrames::load)
            .or_else(|| ctx.res.sheet(ctx.gfx, &assets, "noteSkins/NOTE_assets").and_then(NoteFrames::load));
        let splash_sheet = ctx.res.sheet(ctx.gfx, &assets, "noteSplashes/noteSplashes");
        let health_bar = ctx.res.image(ctx.gfx, &assets, "healthBar");
        let icon_bf = ctx.res.image(ctx.gfx, &assets, &format!("icons/icon-{}", bf.file.healthicon));
        let icon_dad = ctx.res.image(ctx.gfx, &assets, &format!("icons/icon-{}", dad.file.healthicon));
        let rating_images = field
            .ratings
            .iter()
            .filter_map(|r| ctx.res.image(ctx.gfx, &assets, &r.image).map(|s| (r.name.clone(), s)))
            .collect();
        let digit_images = (0..10).map(|n| ctx.res.image(ctx.gfx, &assets, &format!("num{n}"))).collect();
        let countdown_images = [
            ctx.res.image(ctx.gfx, &assets, "ready"),
            ctx.res.image(ctx.gfx, &assets, "set"),
            ctx.res.image(ctx.gfx, &assets, "go"),
        ];

        let mut scene = PlayScene {
            song_name: song_name.to_string(),
            difficulty: difficulty.to_string(),
            song,
            field,
            beats: BeatTracker::new(),
            zoom: stage.default_zoom,
            stage,
            layers,
            bf,
            dad,
            gf,
            gf_speed: 1,
            note_frames,
            splash_sheet,
            health_bar,
            layout: Layout::load(&assets),
            icon_bf,
            icon_dad,
            rating_images,
            digit_images,
            countdown_images,
            inst,
            voices,
            duration_ms,
            cam_x: 0.0,
            cam_y: 0.0,
            cam_target: (0.0, 0.0),
            hud_zoom: 1.0,
            zooming: false,
            icon_scale: [1.0; 2],
            score_bop: 1.0,
            popups: Vec::new(),
            splashes: Vec::new(),
            countdown: Vec::new(),
            rng: 0x9E37_79B9,
            phase: Phase::Playing,
            pause_selected: 0,
            pause_buttons: vec![
                Button::new(440.0, 250.0, 400.0, 70.0, "RESUME"),
                Button::new(440.0, 340.0, 400.0, 70.0, "RESTART"),
                Button::new(440.0, 430.0, 400.0, 70.0, "EXIT TO MENU"),
            ],
            pause_button: Button::new(VIRTUAL_W - 96.0, 12.0, 84.0, 62.0, "II"),
            song_started: false,
            finished_result: None,
        };
        scene.focus_camera_on_section(0);
        scene.cam_x = scene.cam_target.0;
        scene.cam_y = scene.cam_target.1;
        scene.field.start_countdown();
        Ok(scene)
    }

    fn load_stage_layers(ctx: &mut Ctx, assets: &crate::assets::Assets, stage: &str) -> Vec<Layer> {
        // The base game stage of week 1. Other stages are scripts in the original
        // engine; they fall back to a plain background here.
        if stage != "stage" {
            return Vec::new();
        }
        let spec: [(&str, f32, f32, f32, f32); 3] = [
            ("stageback", -600.0, -200.0, 1.0, 0.9),
            ("stagefront", -650.0, 600.0, 1.1, 0.9),
            ("stagecurtains", -500.0, -300.0, 0.9, 1.3),
        ];
        spec.iter()
            .filter_map(|&(key, x, y, scale, sf)| {
                ctx.res.image(ctx.gfx, assets, key).map(|sheet| Layer { sheet, x, y, scale, scroll_factor: sf })
            })
            .collect()
    }

    fn random(&mut self, lo: f32, hi: f32) -> f32 {
        // xorshift32: popups do not need a real RNG.
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 17;
        self.rng ^= self.rng << 5;
        lo + (self.rng as f32 / u32::MAX as f32) * (hi - lo)
    }

    fn rate(&self) -> f32 {
        self.field.playback_rate as f32
    }

    // ----------------------------------------------------------------- camera

    /// Port of `PlayState.moveCameraSection` / `moveCamera`.
    fn focus_camera_on_section(&mut self, section: usize) {
        let (gf_section, must_hit) =
            self.song.notes.get(section).map_or((false, true), |s| (s.gf_section, s.must_hit_section));
        self.field.section_gf = gf_section;
        let s = &self.stage;
        self.cam_target = if gf_section {
            self.gf.as_ref().map_or((0.0, 0.0), |g| {
                let (mx, my) = g.midpoint();
                let (cx, cy) = g.file.camera_xy();
                (mx + cx + s.camera_girlfriend[0], my + cy + s.camera_girlfriend[1])
            })
        } else if must_hit {
            let (mx, my) = self.bf.midpoint();
            let (cx, cy) = self.bf.file.camera_xy();
            (mx - 100.0 - cx + s.camera_boyfriend[0], my - 100.0 + cy + s.camera_boyfriend[1])
        } else {
            let (mx, my) = self.dad.midpoint();
            let (cx, cy) = self.dad.file.camera_xy();
            (mx + 150.0 + cx + s.camera_opponent[0], my - 100.0 + cy + s.camera_opponent[1])
        };
    }

    // ----------------------------------------------------------------- events

    fn character_for(&mut self, gf_note: bool, player: bool) -> Option<&mut CharSprite> {
        if gf_note {
            self.gf.as_mut()
        } else if player {
            Some(&mut self.bf)
        } else {
            Some(&mut self.dad)
        }
    }

    fn handle_events(&mut self, ctx: &mut Ctx, events: Vec<GameEvent>) {
        for event in events {
            match event {
                GameEvent::CountdownTick(tick) => self.countdown_tick(ctx, tick),
                GameEvent::StartSong => {
                    if let Some(inst) = self.inst.clone() {
                        ctx.audio.start_song(inst, self.voices.clone(), self.field.playback_rate);
                    }
                    self.song_started = true;
                    self.zooming = ctx.settings.cam_zooms;
                }
                GameEvent::PlayerHit(hit) => {
                    ctx.audio.set_voices_volume(1.0);
                    if !hit.no_animation {
                        let anim = format!("{}{}", SING_ANIMS[hit.lane], hit.anim_suffix);
                        if let Some(c) = self.character_for(hit.gf_note, true) {
                            c.play(&anim);
                            c.state.hold_timer = 0.0;
                        }
                    }
                    if hit.note_type == "Hey!" {
                        self.hey(true, 0.6);
                    }
                }
                GameEvent::OpponentHit(hit) => {
                    ctx.audio.set_voices_volume(1.0);
                    if !hit.no_animation {
                        let anim = format!("{}{}", SING_ANIMS[hit.lane], hit.anim_suffix);
                        if let Some(c) = self.character_for(hit.gf_note, false) {
                            c.play(&anim);
                            c.state.hold_timer = 0.0;
                        }
                    }
                    if hit.note_type == "Hey!" {
                        self.hey(false, 0.6);
                    }
                    self.spawn_splash_if_needed(hit.lane, false, false);
                }
                GameEvent::PlayerMiss(miss) => {
                    ctx.audio.set_voices_volume(0.0);
                    if !miss.no_miss_animation {
                        let anim = format!("{}miss{}", SING_ANIMS[miss.lane], miss.anim_suffix);
                        let anim = anim.replacen("miss-alt", "miss", 1);
                        let target = if miss.gf { self.gf.as_mut() } else { Some(&mut self.bf) };
                        if let Some(c) = target {
                            c.play(&anim);
                        }
                    }
                    if miss.combo_before >= 10 {
                        if let Some(g) = self.gf.as_mut() {
                            g.play("sad");
                            g.state.special_anim = true;
                        }
                    }
                    let n = 1 + (self.random(0.0, 3.0) as usize).min(2);
                    ctx.audio.play_sfx(
                        &format!("missnote{n}"),
                        || ctx.assets.read_audio(&format!("sounds/missnote{n}")),
                        0.2 + self.random(0.0, 0.2),
                    );
                }
                GameEvent::PopUp(p) => self.spawn_popup(&p.rating, p.combo),
                GameEvent::NoteSplash { lane, .. } => self.spawn_splash_if_needed(lane, true, true),
                GameEvent::HitSound { sound, volume } => {
                    ctx.audio.play_sfx(&sound, || ctx.assets.read_audio(&format!("sounds/{sound}")), volume as f32);
                }
                GameEvent::MissSound => {
                    ctx.audio.play_sfx("missnote1", || ctx.assets.read_audio("sounds/missnote1"), 0.3);
                }
                GameEvent::GhostTap { .. } => {}
                GameEvent::ScoreChanged { miss } => {
                    if ctx.settings.score_zoom && !miss {
                        self.score_bop = 1.075;
                    }
                }
                GameEvent::Event(e) => self.chart_event(&e.name, &e.value1, &e.value2),
                GameEvent::Death => {}
            }
        }
    }

    fn countdown_tick(&mut self, ctx: &mut Ctx, tick: u8) {
        let sound = match tick {
            0 => Some("intro3"),
            1 => Some("intro2"),
            2 => Some("intro1"),
            3 => Some("introGo"),
            _ => None,
        };
        if let Some(name) = sound {
            ctx.audio.play_sfx(name, || ctx.assets.read_audio(&format!("sounds/{name}")), 0.6);
        }
        // Everybody dances to the countdown.
        let beat = i32::from(tick);
        self.dad.bop(beat, 1);
        self.bf.bop(beat, 1);
        if let Some(g) = self.gf.as_mut() {
            g.bop(beat, self.gf_speed);
        }
        if (1..=3).contains(&tick) {
            if let Some(sheet) = self.countdown_images[usize::from(tick) - 1].clone() {
                let duration = (self.field.conductor.crochet / 1000.0) as f32 / self.rate();
                self.countdown.push(CountdownImage { sheet, age: 0.0, duration });
            }
        }
        self.icon_scale = [1.2; 2];
    }

    fn hey(&mut self, player: bool, duration: f32) {
        let target = if player { &mut self.bf } else { &mut self.dad };
        if target.state.has_animation("hey") {
            target.play("hey");
            target.state.special_anim = true;
            target.state.hey_timer = duration;
        }
        if let Some(g) = self.gf.as_mut() {
            let name = if g.state.has_animation("cheer") { "cheer" } else { "hey" };
            if g.state.has_animation(name) {
                g.play(name);
                g.state.special_anim = true;
                g.state.hey_timer = duration;
            }
        }
    }

    /// The chart events that the base game relies on.
    fn chart_event(&mut self, name: &str, v1: &str, v2: &str) {
        match name {
            "Hey!" => {
                let duration = v2.parse::<f32>().unwrap_or(0.6).max(0.0);
                let target = v1.trim().to_lowercase();
                let gf_only = matches!(target.as_str(), "gf" | "girlfriend" | "1");
                let bf_only = matches!(target.as_str(), "bf" | "boyfriend" | "0");
                if gf_only {
                    if let Some(g) = self.gf.as_mut() {
                        g.play("cheer");
                        g.state.special_anim = true;
                        g.state.hey_timer = duration;
                    }
                } else {
                    // A bare "Hey!" event makes the player cheer; the girlfriend joins in `hey`.
                    let _ = bf_only;
                    self.hey(true, duration);
                }
            }
            "Set GF Speed" => self.gf_speed = v1.parse::<i32>().unwrap_or(1).max(1),
            "Add Camera Zoom" => {
                if self.zoom < 1.35 {
                    self.zoom += v1.parse::<f32>().unwrap_or(0.015);
                    self.hud_zoom += v2.parse::<f32>().unwrap_or(0.03);
                }
            }
            "Play Animation" => {
                let c = match v2.trim().to_lowercase().as_str() {
                    "dad" | "opponent" | "1" => Some(&mut self.dad),
                    "gf" | "girlfriend" | "2" => self.gf.as_mut(),
                    _ => Some(&mut self.bf),
                };
                if let Some(c) = c {
                    c.play(v1.trim());
                    c.state.special_anim = true;
                }
            }
            "Camera Follow Pos" => {
                if let (Ok(x), Ok(y)) = (v1.trim().parse::<f32>(), v2.trim().parse::<f32>()) {
                    self.cam_target = (x, y);
                }
            }
            "Change Scroll Speed" => {
                if let Ok(mult) = v1.trim().parse::<f64>() {
                    let speed = self.field.settings.song_scroll_speed(self.song.speed) * mult;
                    self.field.set_song_speed(speed);
                }
            }
            other => log::debug!("chart event '{other}' is not implemented"),
        }
    }

    fn spawn_popup(&mut self, rating: &str, combo: u32) {
        // Like the original, a new judgement replaces the previous pop-ups.
        self.popups.clear();
        let (cool_x, center_y) = (VIRTUAL_W * 0.35, VIRTUAL_H / 2.0);
        let rating_sheet = self.rating_images.iter().find(|(n, _)| n == rating).map(|(_, s)| s.clone());
        if let Some(sheet) = rating_sheet {
            let (_, h) = sheet.frame_size(0);
            let vy = -self.random(140.0, 175.0);
            let vx = -self.random(0.0, 10.0);
            self.popups.push(Popup {
                sheet,
                frame: 0,
                x: cool_x - 40.0,
                y: center_y - h * 0.7 / 2.0 - 60.0,
                vx,
                vy,
                ay: 550.0,
                scale: 0.7,
                age: 0.0,
                fade_delay: (self.field.conductor.crochet / 1000.0) as f32 / self.rate(),
                fade_time: 0.2 / self.rate(),
            });
        }
        // Combo digits are shown from 10 notes on, and on every miss-free hit afterwards.
        if combo >= 10 || combo == 0 {
            let text = format!("{combo:03}");
            for (i, ch) in text.chars().enumerate() {
                let Some(d) = ch.to_digit(10) else { continue };
                let Some(sheet) = self.digit_images[d as usize].clone() else { continue };
                let (_, h) = sheet.frame_size(0);
                let vy = -self.random(140.0, 160.0);
                let vx = self.random(-5.0, 5.0);
                self.popups.push(Popup {
                    sheet,
                    frame: 0,
                    x: cool_x + 43.0 * i as f32 - 90.0,
                    y: center_y + 80.0 - h * 0.5 / 2.0,
                    vx,
                    vy,
                    ay: 600.0,
                    scale: 0.5,
                    age: 0.0,
                    fade_delay: (self.field.conductor.crochet / 1000.0) as f32 * 2.0 / self.rate(),
                    fade_time: 0.2 / self.rate(),
                });
            }
        }
    }

    fn spawn_splash_if_needed(&mut self, lane: Lane, player: bool, enabled: bool) {
        if !enabled || self.splash_sheet.is_none() || self.field.settings.splash_alpha <= 0.0 {
            return;
        }
        let variant = if self.random(0.0, 1.0) < 0.5 { 1 } else { 2 };
        self.splashes.push(Splash { lane, player, variant, age: 0.0 });
    }

    // ------------------------------------------------------------------ pause

    fn pause(&mut self, ctx: &mut Ctx) {
        if self.phase != Phase::Playing {
            return;
        }
        self.phase = Phase::Paused;
        self.field.paused = true;
        self.pause_selected = 0;
        ctx.audio.pause_song();
        ctx.input.release_all();
        for lane in 0..LANES {
            self.field.key_released(lane);
        }
    }

    fn resume(&mut self, ctx: &mut Ctx) {
        self.phase = Phase::Playing;
        self.field.paused = false;
        ctx.audio.resume_song();
    }

    fn pause_choice(&mut self, ctx: &mut Ctx, index: usize) -> Transition {
        match index {
            0 => {
                self.resume(ctx);
                Transition::None
            }
            1 => {
                ctx.audio.stop_song();
                Transition::Play { song: self.song_name.clone(), difficulty: self.difficulty.clone() }
            }
            _ => {
                ctx.audio.stop_song();
                Transition::Menu
            }
        }
    }

    fn results(&self, died: bool) -> ResultsData {
        let f = &self.field;
        ResultsData {
            song: self.song.song.clone(),
            difficulty: self.difficulty.clone(),
            score: f.song_score,
            misses: f.song_misses,
            accuracy: f.rating_percent,
            rating_name: f.rating_name.clone(),
            full_combo: f.rating_fc.clone(),
            hits: [
                f.ratings.first().map_or(0, |r| r.hits),
                f.ratings.get(1).map_or(0, |r| r.hits),
                f.ratings.get(2).map_or(0, |r| r.hits),
                f.ratings.get(3).map_or(0, |r| r.hits),
            ],
            died,
            botplay: f.settings.gameplay.botplay,
        }
    }

    // ------------------------------------------------------------------ update

    fn update_beats(&mut self) {
        let events = self.beats.update(
            &self.field.conductor,
            f64::from(self.field.settings.note_offset),
            &self.song.notes,
        );
        for e in events {
            match e {
                BeatEvent::Beat(beat) => {
                    if beat < 0 {
                        continue;
                    }
                    if let Some(g) = self.gf.as_mut() {
                        g.bop(beat, self.gf_speed);
                    }
                    self.bf.bop(beat, 1);
                    self.dad.bop(beat, 1);
                    self.icon_scale = [1.2; 2];
                    if self.zooming && self.zoom < 1.35 && beat % 4 == 0 {
                        self.zoom += 0.015;
                        self.hud_zoom += 0.03;
                    }
                }
                BeatEvent::Section(section) => {
                    self.focus_camera_on_section(usize::try_from(section).unwrap_or(0));
                }
                BeatEvent::Step(_) => {}
            }
        }
    }

    fn update_camera(&mut self, dt: f32) {
        let rate = self.rate();
        let follow = 1.0 - (-dt * 2.4 * self.stage.camera_speed * rate).exp();
        self.cam_x += (self.cam_target.0 - self.cam_x) * follow;
        self.cam_y += (self.cam_target.1 - self.cam_y) * follow;
        let decay = (-dt * 3.125 * rate).exp();
        self.zoom = self.stage.default_zoom + (self.zoom - self.stage.default_zoom) * decay;
        self.hud_zoom = 1.0 + (self.hud_zoom - 1.0) * decay;
        let icon = (-dt * 9.0 * rate).exp();
        for s in &mut self.icon_scale {
            *s = 1.0 + (*s - 1.0) * icon;
        }
        self.score_bop = 1.0 + (self.score_bop - 1.0) * (-dt * 9.0).exp();
    }

    fn finish(&mut self, ctx: &mut Ctx) -> Transition {
        let died = self.field.end_song(self.duration_ms);
        ctx.audio.stop_song();
        self.phase = Phase::Done;
        let result = self.results(died || self.field.is_dead);
        self.finished_result = Some(result.clone());
        Transition::Results(result)
    }

    fn song_over(&self, ctx: &Ctx) -> bool {
        if !self.song_started {
            return false;
        }
        let end = if self.duration_ms > 0.0 {
            self.duration_ms
        } else {
            // No audio data: fall back to the last note plus a short tail.
            self.song.notes.iter().flat_map(|s| s.notes.iter()).map(|n| n.time + n.length).fold(0.0, f64::max) + 2000.0
        };
        let clock_done = self.field.conductor.song_position >= end;
        clock_done || (ctx.audio.available() && ctx.audio.song_finished() && self.field.conductor.song_position > 1000.0)
    }
}

impl Scene for PlayScene {
    fn event(&mut self, ctx: &mut Ctx, ev: &UiEvent) -> Transition {
        match (self.phase, ev) {
            (Phase::Playing, UiEvent::Nav(Nav::Back)) | (Phase::Playing, UiEvent::Blur) => {
                self.pause(ctx);
                Transition::None
            }
            (Phase::Playing, UiEvent::Pointer { phase: PointerPhase::Down, x, y, .. }) => {
                if self.pause_button.contains(*x, *y) {
                    self.pause(ctx);
                }
                Transition::None
            }
            (Phase::Paused, UiEvent::Nav(nav)) => match nav {
                Nav::Up => {
                    self.pause_selected = (self.pause_selected + self.pause_buttons.len() - 1) % self.pause_buttons.len();
                    Transition::None
                }
                Nav::Down => {
                    self.pause_selected = (self.pause_selected + 1) % self.pause_buttons.len();
                    Transition::None
                }
                Nav::Accept => {
                    let i = self.pause_selected;
                    self.pause_choice(ctx, i)
                }
                Nav::Back => {
                    self.resume(ctx);
                    Transition::None
                }
                _ => Transition::None,
            },
            (Phase::Paused, UiEvent::Pointer { phase: PointerPhase::Down, x, y, .. }) => {
                if let Some(i) = self.pause_buttons.iter().position(|b| b.contains(*x, *y)) {
                    self.pause_selected = i;
                    return self.pause_choice(ctx, i);
                }
                Transition::None
            }
            _ => Transition::None,
        }
    }

    fn owns_pointer(&self, x: f32, y: f32) -> bool {
        self.phase != Phase::Playing || self.pause_button.contains(x, y)
    }

    fn wants_lane_input(&self) -> bool {
        self.phase == Phase::Playing
    }

    fn update(&mut self, ctx: &mut Ctx, dt: f32) -> Transition {
        if self.phase != Phase::Playing {
            return Transition::None;
        }
        let dt = dt.min(0.1); // a long hitch must not teleport the song

        let audio_time = ctx.audio.song_position_ms();
        for lane in ctx.input.take_pressed() {
            self.field.key_pressed(lane, audio_time);
        }
        for lane in ctx.input.take_released() {
            self.field.key_released(lane);
        }
        let hold = ctx.input.held();
        self.field.update(f64::from(dt), audio_time, hold);
        let events = self.field.take_events();
        let died = events.iter().any(|e| matches!(e, GameEvent::Death));
        self.handle_events(ctx, events);

        self.update_beats();
        let rate = self.rate();
        let conductor = self.field.conductor.clone();
        self.bf.player_dance(&conductor, rate);
        self.bf.update(dt, rate, &conductor);
        self.dad.update(dt, rate, &conductor);
        if let Some(g) = self.gf.as_mut() {
            g.update(dt, rate, &conductor);
        }
        self.update_camera(dt);

        for p in &mut self.popups {
            p.update(dt);
        }
        self.popups.retain(|p| !p.dead());
        for s in &mut self.splashes {
            s.age += dt;
        }
        self.splashes.retain(|s| s.age < 0.6);
        for c in &mut self.countdown {
            c.age += dt;
        }
        self.countdown.retain(|c| c.age < c.duration);

        if died {
            ctx.audio.stop_song();
            self.phase = Phase::Done;
            return Transition::Results(self.results(true));
        }
        if self.song_over(ctx) {
            return self.finish(ctx);
        }
        Transition::None
    }

    fn draw(&mut self, ctx: &mut Ctx) {
        let (gfx, font) = (&mut *ctx.gfx, ctx.font);
        gfx.begin([0.05, 0.05, 0.08, 1.0]);

        // World.
        let cam = Cam::looking_at(self.cam_x, self.cam_y, self.zoom);
        for layer in &self.layers {
            let d = cam.frame(layer.x, layer.y, layer.scroll_factor, layer.scale);
            layer.sheet.draw(gfx, 0, &d);
        }
        if let Some(g) = &self.gf {
            g.draw(gfx, &cam, 1.0);
        }
        self.dad.draw(gfx, &cam, 1.0);
        self.bf.draw(gfx, &cam, 1.0);

        // HUD.
        let hud = Cam { scroll_x: 0.0, scroll_y: 0.0, zoom: self.hud_zoom };
        self.draw_note_field(gfx, &hud);
        self.draw_health_bar(gfx, font, &hud);

        for p in &self.popups {
            let (x, y) = hud.map(p.x, p.y, 1.0);
            let mut d = FrameDraw::at(x, y);
            d.scale_x = p.scale * hud.zoom;
            d.scale_y = p.scale * hud.zoom;
            d.tint[3] = p.alpha();
            p.sheet.draw(gfx, p.frame, &d);
        }
        for c in &self.countdown {
            let (w, h) = c.sheet.frame_size(0);
            let alpha = 1.0 - (c.age / c.duration).clamp(0.0, 1.0);
            let mut d = FrameDraw::at((VIRTUAL_W - w) / 2.0, (VIRTUAL_H - h) / 2.0);
            d.tint[3] = alpha;
            c.sheet.draw(gfx, 0, &d);
        }

        self.draw_touch_overlay(ctx);
        let (gfx, font) = (&mut *ctx.gfx, ctx.font);
        self.pause_button.draw(gfx, font, false);
        if self.phase == Phase::Paused {
            gfx.rect(0.0, 0.0, VIRTUAL_W, VIRTUAL_H, [0.0, 0.0, 0.0, 0.6]);
            font.draw_outlined(gfx, "PAUSED", VIRTUAL_W / 2.0, 150.0, 72.0, [1.0; 4], Align::Center);
            for (i, b) in self.pause_buttons.iter().enumerate() {
                b.draw(gfx, font, i == self.pause_selected);
            }
        }
    }
}

impl PlayScene {
    fn draw_note_field(&self, gfx: &mut Gfx, hud: &Cam) {
        let Some(frames) = &self.note_frames else { return };
        let settings = &self.field.settings;
        let sheet = &frames.sheet;
        let (still_w, still_h) = sheet.frame_size(frames.still[0]);
        let (box_w, box_h) = (still_w * NOTE_SCALE, still_h * NOTE_SCALE);

        let strum_alpha = |player: bool| -> f32 {
            if player {
                1.0
            } else if !settings.opponent_strums {
                0.0
            } else if settings.middle_scroll {
                0.35
            } else {
                1.0
            }
        };
        let centre = |player: bool, lane: Lane| -> (f32, f32) {
            let (x, y) = strum_origin(&self.layout, settings, player, lane);
            (x + box_w / 2.0, y + box_h / 2.0)
        };
        let palette = |lane: Lane| Some(Palette::from_argb(ARROW_RGB[lane]));

        // Draws a frame centred on a point (like Flixel's centred offsets).
        let draw_centred = |gfx: &mut Gfx, frame: usize, cx: f32, cy: f32, scale: f32, alpha: f32, pal: Option<Palette>, flip_y: bool| {
            let (fw, fh) = sheet.frame_size(frame);
            let (sx, sy) = hud.map(cx - fw * scale / 2.0, cy - fh * scale / 2.0, 1.0);
            let mut d = FrameDraw::at(sx, sy);
            d.scale_x = scale * hud.zoom;
            d.scale_y = scale * hud.zoom;
            d.tint[3] = alpha;
            d.palette = pal;
            d.flip_y = flip_y;
            sheet.draw(gfx, frame, &d);
        };

        // Receptors.
        for player in [false, true] {
            let strums = if player { &self.field.player_strums } else { &self.field.opponent_strums };
            let alpha = strum_alpha(player);
            if alpha <= 0.0 {
                continue;
            }
            for (lane, strum) in strums.iter().enumerate() {
                let (cx, cy) = centre(player, lane);
                let frame = frames.strum_frame(lane, strum.anim, strum.anim_time as f32);
                let pal = if strum.rgb_enabled() { palette(lane) } else { None };
                draw_centred(gfx, frame, cx, cy, NOTE_SCALE, alpha, pal, false);
            }
        }

        // Notes: sustains first so that heads are drawn over them.
        let down = settings.down_scroll;
        let dir = if down { 1.0 } else { -1.0 };
        let mut notes: Vec<&Note> = self.field.active_notes().filter(|n| n.spawned).collect();
        notes.sort_by_key(|n| !n.is_sustain_note);
        for note in notes {
            let player = note.must_press;
            let alpha = strum_alpha(player) * note.visual_alpha() as f32;
            if alpha <= 0.0 {
                continue;
            }
            let (cx, cy) = centre(player, note.note_data);
            let distance = self.field.note_distance(note) as f32;
            let line_y = cy + dir * distance;
            if !(-400.0..=VIRTUAL_H + 400.0).contains(&line_y) {
                continue;
            }
            let pal = palette(note.note_data);
            if !note.is_sustain_note {
                draw_centred(gfx, frames.note[note.note_data], cx, line_y, NOTE_SCALE, alpha, pal, false);
                continue;
            }
            self.draw_sustain(gfx, hud, frames, note, (cx, cy), line_y, down, alpha, pal);
        }

        // Splashes.
        if let Some(splash_sheet) = &self.splash_sheet {
            for s in &self.splashes {
                let prefix = format!("note splash {} {}", NOTE_COLORS[s.lane], s.variant);
                let list = splash_sheet.atlas.frames_by_prefix(&prefix);
                if list.is_empty() {
                    continue;
                }
                let idx = ((s.age * 24.0) as usize).min(list.len() - 1);
                let (cx, cy) = centre(s.player, s.lane);
                let (fw, fh) = splash_sheet.frame_size(list[idx]);
                let scale = 0.8;
                let (sx, sy) = hud.map(cx - fw * scale / 2.0, cy - fh * scale / 2.0, 1.0);
                let mut d = FrameDraw::at(sx, sy);
                d.scale_x = scale * hud.zoom;
                d.scale_y = scale * hud.zoom;
                d.tint[3] = settings.splash_alpha as f32;
                d.palette = palette(s.lane);
                splash_sheet.draw(gfx, list[idx], &d);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_sustain(
        &self,
        gfx: &mut Gfx,
        hud: &Cam,
        frames: &NoteFrames,
        note: &Note,
        strum_centre: (f32, f32),
        line_y: f32,
        down: bool,
        alpha: f32,
        pal: Option<Palette>,
    ) {
        let sheet = &frames.sheet;
        let Some(parent) = note.parent else { return };
        let head = self.field.note(parent);
        let Some(index) = head.tail.iter().position(|&id| id == note.id) else { return };
        let is_end = index + 1 == head.tail.len();
        let frame = if is_end { frames.hold_end[note.note_data] } else { frames.hold[note.note_data] };
        let (fw, fh) = sheet.frame_size(frame);
        let width = fw * NOTE_SCALE;

        // A piece spans the distance to the next piece; the last piece keeps its natural height.
        let mut height = fh * NOTE_SCALE;
        if !is_end {
            let next = self.field.note(head.tail[index + 1]);
            height = (self.field.note_distance(next) - self.field.note_distance(note)).abs() as f32;
        }
        if height <= 0.0 {
            return;
        }
        let (mut top, mut bottom) = if down { (line_y - height, line_y) } else { (line_y, line_y + height) };

        // Texture rows of the visible top and bottom edge (flipped when scrolling down).
        let Some(base) = sheet.quad(frame, &FrameDraw::at(0.0, 0.0)) else { return };
        let (mut v_top, mut v_bot) = if down { (base.uv[3], base.uv[1]) } else { (base.uv[1], base.uv[3]) };

        // Hit pieces are eaten by the receptor.
        if self.field.sustain_needs_clip(note) {
            let centre_y = strum_centre.1;
            let full = bottom - top;
            if !down && top < centre_y {
                let cut = (centre_y - top).min(full);
                v_top += (v_bot - v_top) * (cut / full);
                top += cut;
            } else if down && bottom > centre_y {
                let cut = (bottom - centre_y).min(full);
                v_bot -= (v_bot - v_top) * (cut / full);
                bottom -= cut;
            }
            if bottom - top <= 0.5 {
                return;
            }
        }

        let (x0, y0) = hud.map(strum_centre.0 - width / 2.0, top, 1.0);
        let mut q = Quad::new(x0, y0, width * hud.zoom, (bottom - top) * hud.zoom);
        q.uv = [base.uv[0], v_top, base.uv[2], v_bot];
        q.tint[3] = alpha;
        q.palette = pal;
        gfx.push(sheet.tex, q);
    }

    fn draw_health_bar(&self, gfx: &mut Gfx, font: &crate::font::Font, hud: &Cam) {
        let settings = &self.field.settings;
        if settings.hide_hud {
            return;
        }
        let bar_alpha = settings.health_bar_alpha as f32;
        let bar_y = if settings.down_scroll { self.layout.health_bar_y_down } else { self.layout.health_bar_y_up };
        let health = (self.field.health() / 2.0).clamp(0.0, 1.0) as f32;
        let (bar_w, bar_h) = self.health_bar.as_ref().map_or((601.0, 19.0), |s| s.frame_size(0));
        let bar_x = (VIRTUAL_W - bar_w) / 2.0 + self.layout.health_bar_offset_x;

        // Colour fill: the opponent owns the left part, the player grows from the right.
        let fill_w = bar_w - 6.0;
        let fill_h = bar_h - 6.0;
        let [dr, dg, db] = self.dad.file.health_color();
        let [br, bg, bb] = self.bf.file.health_color();
        let col = |r: u8, g: u8, b: u8| [f32::from(r) / 255.0, f32::from(g) / 255.0, f32::from(b) / 255.0, bar_alpha];
        let player_w = fill_w * health;
        let rect = |gfx: &mut Gfx, x: f32, y: f32, w: f32, h: f32, c: [f32; 4]| {
            let (sx, sy) = hud.map(x, y, 1.0);
            gfx.rect(sx, sy, w * hud.zoom, h * hud.zoom, c);
        };
        rect(gfx, bar_x + 3.0, bar_y + 3.0, fill_w - player_w, fill_h, col(dr, dg, db));
        rect(gfx, bar_x + 3.0 + fill_w - player_w, bar_y + 3.0, player_w, fill_h, col(br, bg, bb));
        if let Some(bar) = &self.health_bar {
            let (sx, sy) = hud.map(bar_x, bar_y, 1.0);
            let mut d = FrameDraw::at(sx, sy);
            d.scale_x = hud.zoom;
            d.scale_y = hud.zoom;
            d.tint[3] = bar_alpha;
            bar.draw(gfx, 0, &d);
        }

        // Icons ride on the border between the two colours.
        let bar_center = bar_x + 3.0 + fill_w * (1.0 - health);
        let percent = health * 100.0;
        let icon_offset = 26.0;
        let icons = [
            (&self.icon_bf, self.icon_scale[0], true, bar_center + (150.0 * self.icon_scale[0] - 150.0) / 2.0 - icon_offset, percent < 20.0),
            (&self.icon_dad, self.icon_scale[1], false, bar_center - (150.0 * self.icon_scale[1]) / 2.0 - icon_offset * 2.0, percent > 80.0),
        ];
        for (sheet, scale, flip, x, losing) in icons {
            let Some(sheet) = sheet else { continue };
            let (sw, sh) = (sheet.width, sheet.height);
            let frames = ((sw / 150.0) as usize).max(1);
            let frame = usize::from(losing && frames > 1);
            let (u0, u1) = (frame as f32 * 150.0 / sw, (frame as f32 + 1.0) * 150.0 / sw);
            let size = 150.0 * scale * self.layout.icon_scale;
            // Icons are scaled around their centre.
            let cx = x + 75.0 * scale;
            let cy = bar_y - 75.0 + 75.0;
            let (sx, sy) = hud.map(cx - size / 2.0, cy - size / 2.0, 1.0);
            let mut q = Quad::new(sx, sy, size * hud.zoom, size * hud.zoom * (sh / 150.0));
            q.uv = if flip { [u1, 0.0, u0, 1.0] } else { [u0, 0.0, u1, 1.0] };
            q.tint[3] = bar_alpha;
            gfx.push(sheet.tex, q);
        }

        // Score line and song title.
        let (tx, ty) = hud.map(bar_x + bar_w / 2.0, bar_y + self.layout.score_offset_y, 1.0);
        font.draw_outlined(gfx, &self.field.score_text(), tx, ty, self.layout.score_size * self.score_bop * hud.zoom, [1.0; 4], Align::Center);
        let (tx, ty) = hud.map(self.layout.title_x, self.layout.title_y, 1.0);
        font.draw_outlined(gfx, &self.song.song, tx, ty, self.layout.title_size * hud.zoom, [1.0; 4], Align::Center);
    }

    fn draw_touch_overlay(&self, ctx: &mut Ctx) {
        if !ctx.touch_ui {
            return;
        }
        let alpha = ctx.settings.touch_lane_alpha as f32;
        let held = ctx.input.held();
        let lane_w = VIRTUAL_W / LANES as f32;
        for lane in 0..LANES {
            let x = lane as f32 * lane_w;
            let shade = if held[lane] { alpha * 0.7 } else { alpha * 0.18 };
            ctx.gfx.rect(x + 2.0, 0.0, lane_w - 4.0, VIRTUAL_H, [1.0, 1.0, 1.0, shade * 0.5]);
            ctx.font.draw(ctx.gfx, LANE_NAMES[lane], x + lane_w / 2.0, self.layout.touch_label_y, self.layout.touch_label_size, [1.0, 1.0, 1.0, alpha], Align::Center);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ayanami_core::Settings;

    #[test]
    fn default_strum_layout_matches_the_original() {
        let s = Settings::default();
        // Opponent on the left half, player on the right half, 112 px apart.
        assert_eq!(strum_origin(&Layout::default(), &s, false, 0), (92.0, 50.0));
        assert_eq!(strum_origin(&Layout::default(), &s, true, 0), (732.0, 50.0));
        let (x1, _) = strum_origin(&Layout::default(), &s, true, 1);
        assert!((x1 - 732.0 - SWAG_WIDTH).abs() < 1e-3);
    }

    #[test]
    fn down_scroll_moves_strums_to_the_bottom() {
        let mut s = Settings::default();
        s.down_scroll = true;
        assert_eq!(strum_origin(&Layout::default(), &s, true, 0).1, VIRTUAL_H - 150.0);
    }

    #[test]
    fn middle_scroll_centres_the_player() {
        let mut s = Settings::default();
        s.middle_scroll = true;
        let first = strum_origin(&Layout::default(), &s, true, 0).0;
        let last = strum_origin(&Layout::default(), &s, true, 3).0 + SWAG_WIDTH;
        assert!(((first + last) / 2.0 - VIRTUAL_W / 2.0).abs() < 8.0, "{first} {last}");
    }

    #[test]
    fn popup_fades_after_its_delay() {
        let sheet = Rc::new(Sheet {
            tex: crate::gfx::TexId(0),
            atlas: ayanami_core::sparrow::Atlas::default(),
            width: 1.0,
            height: 1.0,
        });
        let mut p = Popup { sheet, frame: 0, x: 0.0, y: 0.0, vx: 0.0, vy: -100.0, ay: 100.0, scale: 1.0, age: 0.0, fade_delay: 0.5, fade_time: 0.5 };
        assert_eq!(p.alpha(), 1.0);
        p.update(0.5);
        assert_eq!(p.alpha(), 1.0);
        p.update(0.25);
        assert!((p.alpha() - 0.5).abs() < 1e-5);
        p.update(0.5);
        assert!(p.dead());
    }
}
