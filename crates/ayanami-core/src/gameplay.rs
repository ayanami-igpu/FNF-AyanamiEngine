//! The note field: spawning, hit detection, sustains, health and scoring.
//!
//! Port of the gameplay half of `states/PlayState.hx` together with the logic of
//! `objects/Note.hx` and `objects/StrumNote.hx` (their sprite/animation parts
//! live in the app crate).
//!
//! [`PlayField`] never plays a sound or draws anything. Instead it records
//! [`GameEvent`]s that the app drains once per frame with
//! [`PlayField::take_events`] to start animations, sounds and pop-ups.
//!
//! # Driving a `PlayField`
//!
//! ```text
//! let mut field = PlayField::new(&song, &settings);
//! field.start_countdown();
//! loop {
//!     // on every key press / touch down:   field.key_pressed(lane, audio_time);
//!     // on every key release / touch up:   field.key_released(lane);
//!     field.update(frame_seconds, audio_time, held_lanes);
//!     for event in field.take_events() { /* play animations, sounds, ... */ }
//! }
//! ```

use std::collections::{HashMap, VecDeque};

use crate::chart::{ChartEvent, Song};
use crate::conductor::Conductor;
use crate::rating::{full_combo_label, rating_name_for, Rating};
use crate::settings::Settings;

/// A note column: `0` left, `1` down, `2` up, `3` right.
pub type Lane = usize;
/// Index of a note inside the [`PlayField`] note arena.
pub type NoteId = usize;

/// Number of lanes per side.
pub const LANES: usize = 4;
/// Upper bound of the health bar (`healthBar` bounds are `0..=2`).
pub const MAX_HEALTH: f64 = 2.0;
/// Health at the start of a song.
pub const STARTING_HEALTH: f64 = 1.0;
/// Width of one lane in pixels (`Note.swagWidth = 160 * 0.7`).
pub const NOTE_WIDTH: f64 = 160.0 * 0.7;
/// Pixels travelled per millisecond and unit of scroll speed.
pub const PIXELS_PER_MS: f64 = 0.45;

/// A note (head or sustain piece). Port of the data side of `objects/Note.hx`.
#[derive(Debug, Clone)]
pub struct Note {
    pub id: NoteId,
    /// Hit time in milliseconds (includes the global note offset).
    pub strum_time: f64,
    pub note_data: Lane,
    /// `true` when the player has to hit the note.
    pub must_press: bool,
    pub is_sustain_note: bool,
    /// Sustain length in milliseconds (head notes only).
    pub sustain_length: f64,
    pub note_type: String,
    pub anim_suffix: String,
    pub gf_note: bool,

    pub can_be_hit: bool,
    pub too_late: bool,
    pub was_good_hit: bool,
    pub missed: bool,
    pub ignore_note: bool,
    pub hit_by_opponent: bool,
    pub spawned: bool,
    pub block_hit: bool,
    /// `false` once the note was removed from the field.
    pub alive: bool,

    /// The previous note of the chain (a note is its own predecessor if it is the first).
    pub prev_note: NoteId,
    /// The head note of a sustain piece.
    pub parent: Option<NoteId>,
    /// The sustain pieces of a head note.
    pub tail: Vec<NoteId>,

    pub early_hit_mult: f64,
    pub late_hit_mult: f64,
    pub low_priority: bool,
    pub hit_health: f64,
    pub miss_health: f64,
    /// Hitting this note counts as a miss (e.g. hurt notes).
    pub hit_causes_miss: bool,
    pub no_animation: bool,
    pub no_miss_animation: bool,
    pub splash_disabled: bool,
    pub rating_disabled: bool,
    pub hitsound: String,
    pub hitsound_disabled: bool,
    pub mult_speed: f64,

    /// Name of the rating the note was hit with (`"unknown"` before).
    pub rating: String,
    pub rating_mod: f64,
}

impl Note {
    fn new(id: NoteId, strum_time: f64, note_data: Lane, prev_note: NoteId, is_sustain: bool) -> Self {
        Self {
            id,
            strum_time,
            note_data,
            must_press: false,
            is_sustain_note: is_sustain,
            sustain_length: 0.0,
            note_type: String::new(),
            anim_suffix: String::new(),
            gf_note: false,
            can_be_hit: false,
            too_late: false,
            was_good_hit: false,
            missed: false,
            ignore_note: false,
            hit_by_opponent: false,
            spawned: false,
            block_hit: false,
            alive: true,
            prev_note,
            parent: None,
            tail: Vec::new(),
            early_hit_mult: if is_sustain { 0.0 } else { 1.0 },
            late_hit_mult: 1.0,
            low_priority: false,
            hit_health: 0.02,
            miss_health: 0.1,
            hit_causes_miss: false,
            no_animation: false,
            no_miss_animation: false,
            splash_disabled: false,
            rating_disabled: false,
            hitsound: "hitsound".to_string(),
            hitsound_disabled: is_sustain,
            mult_speed: 1.0,
            rating: "unknown".to_string(),
            rating_mod: 0.0,
        }
    }

    /// Applies the built-in behaviour of a note type. Port of `Note.set_noteType`.
    fn set_note_type(&mut self, note_type: &str) {
        self.note_type = note_type.to_string();
        match note_type {
            "Hurt Note" => {
                self.ignore_note = self.must_press;
                self.low_priority = true;
                self.miss_health = if self.is_sustain_note { 0.25 } else { 0.1 };
                self.hit_causes_miss = true;
                self.hitsound = "cancelMenu".to_string();
            }
            "Alt Animation" => self.anim_suffix = "-alt".to_string(),
            "No Animation" => {
                self.no_animation = true;
                self.no_miss_animation = true;
            }
            "GF Sing" => self.gf_note = true,
            _ => {}
        }
    }

    /// Opacity a renderer should use for this note.
    pub fn visual_alpha(&self) -> f64 {
        let base = if self.is_sustain_note { 0.6 } else { 1.0 };
        if self.missed {
            0.35
        } else if self.too_late {
            f64::min(base, 0.3)
        } else {
            base
        }
    }
}

/// Visual state of a strum receptor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StrumAnim {
    Static,
    Pressed,
    Confirm,
}

/// A strum receptor. Port of the logic of `objects/StrumNote.hx`.
#[derive(Debug, Clone)]
pub struct StrumState {
    pub anim: StrumAnim,
    /// Seconds since the current animation started.
    pub anim_time: f64,
    /// When positive, returns to [`StrumAnim::Static`] after this many seconds.
    pub reset_anim: f64,
}

impl Default for StrumState {
    fn default() -> Self {
        Self { anim: StrumAnim::Static, anim_time: 0.0, reset_anim: 0.0 }
    }
}

impl StrumState {
    pub fn play(&mut self, anim: StrumAnim, force: bool) {
        if force || self.anim != anim {
            self.anim = anim;
            self.anim_time = 0.0;
        }
    }

    pub fn update(&mut self, elapsed: f64) {
        self.anim_time += elapsed;
        if self.reset_anim > 0.0 {
            self.reset_anim -= elapsed;
            if self.reset_anim <= 0.0 {
                self.play(StrumAnim::Static, false);
                self.reset_anim = 0.0;
            }
        }
    }

    /// The colour palette shader is only applied while the receptor is lit.
    pub fn rgb_enabled(&self) -> bool {
        self.anim != StrumAnim::Static
    }
}

/// Data shared by player and opponent note hit events.
#[derive(Debug, Clone, PartialEq)]
pub struct NoteHit {
    pub note: NoteId,
    pub lane: Lane,
    pub note_type: String,
    pub is_sustain: bool,
    pub gf_note: bool,
    pub anim_suffix: String,
    pub no_animation: bool,
}

/// A missed note or a wasted key press.
#[derive(Debug, Clone, PartialEq)]
pub struct NoteMiss {
    pub lane: Lane,
    pub note: Option<NoteId>,
    /// The girlfriend reacts instead of the player.
    pub gf: bool,
    pub no_miss_animation: bool,
    pub anim_suffix: String,
    /// The player hit a note that hurts (e.g. "Hurt Note").
    pub hurt_note: bool,
    /// Combo before it was broken (the girlfriend is sad about big combos).
    pub combo_before: u32,
}

/// The rating pop-up shown after hitting a note.
#[derive(Debug, Clone, PartialEq)]
pub struct PopUp {
    pub rating: String,
    pub image: String,
    pub score: i32,
    pub combo: u32,
    pub lane: Lane,
    /// Timing error in milliseconds (`note time - song position`).
    pub ms_diff: f64,
}

/// A chart event reaching its time.
#[derive(Debug, Clone, PartialEq)]
pub struct TimedEvent {
    pub time: f64,
    pub name: String,
    pub value1: String,
    pub value2: String,
}

/// Things that happened during an update, for the presentation layer.
#[derive(Debug, Clone, PartialEq)]
pub enum GameEvent {
    /// Countdown tick `0..=4` (3, 2, 1, Go, start).
    CountdownTick(u8),
    /// The song itself starts: start the audio at position zero.
    StartSong,
    PlayerHit(NoteHit),
    PlayerMiss(NoteMiss),
    OpponentHit(NoteHit),
    PopUp(PopUp),
    NoteSplash { lane: Lane, note_type: String },
    HitSound { sound: String, volume: f64 },
    /// A key was pressed without a note in range while ghost tapping is off.
    MissSound,
    /// A key was pressed without a note in range while ghost tapping is on.
    GhostTap { lane: Lane },
    /// The score / rating text should refresh. `miss` suppresses the score bop.
    ScoreChanged { miss: bool },
    Event(TimedEvent),
    /// Health reached zero.
    Death,
}

/// The note field and everything that scores it.
#[derive(Debug)]
pub struct PlayField {
    pub conductor: Conductor,
    pub settings: Settings,
    pub ratings: Vec<Rating>,

    notes: Vec<Note>,
    unspawn: VecDeque<NoteId>,
    /// Notes currently on screen. Newest first, like the Haxe `notes` group.
    active: Vec<NoteId>,
    event_notes: VecDeque<TimedEvent>,
    events: Vec<GameEvent>,

    pub player_strums: [StrumState; LANES],
    pub opponent_strums: [StrumState; LANES],
    pub strums_blocked: [bool; LANES],

    song_speed: f64,
    pub playback_rate: f64,
    /// How far ahead (ms) notes are spawned.
    pub spawn_time: f64,
    pub note_kill_offset: f64,

    health: f64,
    pub combo: u32,
    pub song_score: i32,
    pub song_misses: u32,
    pub song_hits: u32,
    pub total_played: u32,
    pub total_notes_hit: f64,
    pub rating_percent: f64,
    pub rating_name: String,
    pub rating_fc: String,

    pub started_countdown: bool,
    pub starting_song: bool,
    pub generated_music: bool,
    pub ending_song: bool,
    pub paused: bool,
    pub in_cutscene: bool,
    pub is_dead: bool,
    /// The player character is stunned (set by the app, e.g. on game over).
    pub boyfriend_stunned: bool,
    /// The current section is a girlfriend section (set by the app on section hits).
    pub section_gf: bool,
    pub cpu_controlled: bool,
    pub keys_pressed: Vec<Lane>,

    health_gain: f64,
    health_loss: f64,
    instakill_on_miss: bool,
    practice_mode: bool,
    press_miss_damage: f64,
    countdown_ticks_sent: u8,
    /// Number of identical notes removed while loading the chart.
    pub ghost_notes_cleared: usize,
    player_notes_total: usize,
}

/// Ordering used to pick which note a key press hits. Port of
/// `PlayState.sortHitNotes`: low priority notes last, then earliest first.
fn sort_hit_notes(a: &Note, b: &Note) -> std::cmp::Ordering {
    match (a.low_priority, b.low_priority) {
        (true, false) => std::cmp::Ordering::Greater,
        (false, true) => std::cmp::Ordering::Less,
        _ => a.strum_time.total_cmp(&b.strum_time),
    }
}

impl PlayField {
    /// Builds the note field of a song. Port of `PlayState.generateSong`.
    pub fn new(song: &Song, settings: &Settings) -> Self {
        let playback_rate = settings.gameplay.song_speed.max(0.05);

        let mut conductor = Conductor::new();
        conductor.set_bpm(song.bpm);
        conductor.map_bpm_changes(song);
        conductor.offset = song.offset / playback_rate;
        conductor.safe_zone_offset = settings.safe_zone_offset(playback_rate);

        let mut field = PlayField {
            conductor,
            settings: settings.clone(),
            ratings: Rating::load_default(settings),
            notes: Vec::new(),
            unspawn: VecDeque::new(),
            active: Vec::new(),
            event_notes: VecDeque::new(),
            events: Vec::new(),
            player_strums: Default::default(),
            opponent_strums: Default::default(),
            strums_blocked: [false; LANES],
            song_speed: 1.0,
            playback_rate,
            spawn_time: 2000.0,
            note_kill_offset: 350.0,
            health: STARTING_HEALTH,
            combo: 0,
            song_score: 0,
            song_misses: 0,
            song_hits: 0,
            total_played: 0,
            total_notes_hit: 0.0,
            rating_percent: 0.0,
            rating_name: "?".to_string(),
            rating_fc: String::new(),
            started_countdown: false,
            starting_song: true,
            generated_music: false,
            ending_song: false,
            paused: false,
            in_cutscene: false,
            is_dead: false,
            boyfriend_stunned: false,
            section_gf: false,
            cpu_controlled: settings.gameplay.botplay,
            keys_pressed: Vec::new(),
            health_gain: settings.gameplay.health_gain,
            health_loss: settings.gameplay.health_loss,
            instakill_on_miss: settings.gameplay.instakill,
            practice_mode: settings.gameplay.practice,
            press_miss_damage: 0.05,
            countdown_ticks_sent: 0,
            ghost_notes_cleared: 0,
            player_notes_total: 0,
        };
        field.set_song_speed(settings.song_scroll_speed(song.speed));
        field.generate_song(song);
        field.player_notes_total = field
            .notes
            .iter()
            .filter(|n| n.alive && n.must_press && !n.is_sustain_note && !n.ignore_note)
            .count();
        field.add_events(&song.events);
        field
    }

    fn generate_song(&mut self, song: &Song) {
        let note_offset = f64::from(self.settings.note_offset);
        let mut bpm = song.bpm;
        let mut old_note: Option<NoteId> = None;
        // Head notes by (time in 0.1us, lane, side, type) to find duplicates quickly.
        let mut heads: HashMap<(i64, Lane, bool, String), NoteId> = HashMap::new();
        let mut all: Vec<NoteId> = Vec::new();

        for section in &song.notes {
            if section.change_bpm {
                if let Some(section_bpm) = section.bpm {
                    if bpm != section_bpm {
                        bpm = section_bpm;
                    }
                }
            }

            for (i, chart_note) in section.notes.iter().enumerate() {
                if chart_note.data < 0 {
                    continue;
                }
                let lane = (chart_note.data as usize) % LANES;
                let spawn_time = chart_note.time;
                let hold = if chart_note.length.is_nan() { 0.0 } else { chart_note.length };
                let gotta_hit = (chart_note.data as usize) < LANES;
                let note_type = chart_note.note_type.as_str();

                if i != 0 {
                    // Clear ghost notes: identical notes stacked on the same time.
                    let key = ((spawn_time * 10_000.0).round() as i64, lane, gotta_hit, note_type.to_string());
                    if let Some(evil) = heads.remove(&key) {
                        let tail = self.notes[evil].tail.clone();
                        for t in tail {
                            self.notes[t].alive = false;
                        }
                        self.notes[evil].alive = false;
                        self.ghost_notes_cleared += 1;
                    }
                }

                let head_id = self.notes.len();
                let prev = old_note.unwrap_or(head_id);
                let mut head = Note::new(head_id, spawn_time + note_offset, lane, prev, false);
                head.gf_note = section.gf_section && gotta_hit == section.must_hit_section;
                head.anim_suffix = if section.alt_anim && !gotta_hit { "-alt".into() } else { String::new() };
                head.must_press = gotta_hit;
                head.sustain_length = hold;
                head.set_note_type(note_type);
                self.notes.push(head);
                all.push(head_id);
                heads.insert(
                    ((spawn_time * 10_000.0).round() as i64, lane, gotta_hit, note_type.to_string()),
                    head_id,
                );

                let cur_step_crochet = 60.0 / bpm * 1000.0 / 4.0;
                let round_sus = (hold / cur_step_crochet).round() as i64;
                for sus in 0..round_sus.max(0) {
                    let prev = *all.last().expect("head note was just pushed");
                    let id = self.notes.len();
                    let mut piece = Note::new(
                        id,
                        spawn_time + note_offset + cur_step_crochet * sus as f64,
                        lane,
                        prev,
                        true,
                    );
                    piece.anim_suffix = self.notes[head_id].anim_suffix.clone();
                    piece.must_press = gotta_hit;
                    piece.gf_note = self.notes[head_id].gf_note;
                    piece.parent = Some(head_id);
                    let head_type = self.notes[head_id].note_type.clone();
                    piece.set_note_type(&head_type);
                    self.notes.push(piece);
                    all.push(id);
                    self.notes[head_id].tail.push(id);
                }

                old_note = Some(head_id);
            }
        }

        let mut ordered: Vec<NoteId> = all.into_iter().filter(|&id| self.notes[id].alive).collect();
        ordered.sort_by(|&a, &b| self.notes[a].strum_time.total_cmp(&self.notes[b].strum_time));
        self.unspawn = ordered.into();
        self.generated_music = true;
    }

    /// Queues chart events. Port of `PlayState.makeEvent` (events get the note offset too).
    pub fn add_events(&mut self, events: &[ChartEvent]) {
        let note_offset = f64::from(self.settings.note_offset);
        let mut queue: Vec<TimedEvent> = self.event_notes.drain(..).collect();
        for entry in events {
            for event in &entry.events {
                queue.push(TimedEvent {
                    time: entry.time + note_offset,
                    name: event.name.clone(),
                    value1: event.value1.clone(),
                    value2: event.value2.clone(),
                });
            }
        }
        queue.sort_by(|a, b| a.time.total_cmp(&b.time));
        self.event_notes = queue.into();
    }

    // ---------------------------------------------------------------- accessors

    pub fn note(&self, id: NoteId) -> &Note {
        &self.notes[id]
    }

    /// Notes currently on screen, newest first.
    pub fn active_notes(&self) -> impl Iterator<Item = &Note> {
        self.active.iter().map(|&id| &self.notes[id])
    }

    pub fn active_count(&self) -> usize {
        self.active.len()
    }

    /// Notes that have not spawned yet.
    pub fn pending_count(&self) -> usize {
        self.unspawn.len()
    }

    /// Total number of tap notes the player has to hit (sustain pieces excluded).
    ///
    /// Computed when the chart is loaded, so it stays valid while notes are
    /// consumed during the song.
    pub fn player_note_count(&self) -> usize {
        self.player_notes_total
    }

    pub fn health(&self) -> f64 {
        self.health
    }

    pub fn song_speed(&self) -> f64 {
        self.song_speed
    }

    /// Port of `PlayState.set_songSpeed` (without resizing sprites).
    pub fn set_song_speed(&mut self, value: f64) {
        self.song_speed = value;
        self.note_kill_offset =
            f64::max(self.conductor.step_crochet, 350.0 / self.song_speed * self.playback_rate);
    }

    /// Port of `PlayState.set_health`: rounds away float noise.
    pub fn set_health(&mut self, value: f64) {
        self.health = (value * 100_000.0).round() / 100_000.0;
    }

    /// Vertical distance of a note from its strum in pixels, positive = below the
    /// strum for up-scroll. Port of the distance computation in `Note.followStrumNote`.
    pub fn note_distance(&self, note: &Note) -> f64 {
        PIXELS_PER_MS
            * (self.conductor.song_position - note.strum_time)
            * (self.song_speed / self.playback_rate)
            * note.mult_speed
    }

    /// Whether a sustain piece must be clipped at the strum line. Port of the
    /// condition in `Note.clipToStrumNote`.
    pub fn sustain_needs_clip(&self, note: &Note) -> bool {
        let prev = &self.notes[note.prev_note];
        (note.must_press || !note.ignore_note) && (note.was_good_hit || (prev.was_good_hit && !note.can_be_hit))
    }

    /// Drains the events recorded since the last call.
    pub fn take_events(&mut self) -> Vec<GameEvent> {
        std::mem::take(&mut self.events)
    }

    fn strums_mut(&mut self, is_opponent: bool) -> &mut [StrumState; LANES] {
        if is_opponent {
            &mut self.opponent_strums
        } else {
            &mut self.player_strums
        }
    }

    // -------------------------------------------------------------- song flow

    /// Starts the countdown. Port of the core of `PlayState.startCountdown`.
    pub fn start_countdown(&mut self) {
        if self.started_countdown {
            return;
        }
        self.started_countdown = true;
        self.starting_song = true;
        self.conductor.song_position = -self.conductor.crochet * 5.0 + self.conductor.offset;
        self.countdown_ticks_sent = 0;
    }

    /// Jumps to a song time. Port of `PlayState.setSongTime` (audio is the app's job).
    pub fn set_song_time(&mut self, time: f64) {
        self.conductor.song_position = time;
    }

    /// Removes every note that would be hit before `time`. Port of `PlayState.clearNotesBefore`.
    pub fn clear_notes_before(&mut self, time: f64) {
        let pending: Vec<NoteId> = self.unspawn.iter().copied().collect();
        for id in pending {
            if self.notes[id].strum_time - 350.0 < time {
                self.notes[id].ignore_note = true;
                self.notes[id].alive = false;
            }
        }
        self.unspawn.retain(|&id| self.notes[id].alive);

        let on_screen: Vec<NoteId> = self.active.clone();
        for id in on_screen {
            if self.notes[id].strum_time - 350.0 < time {
                self.notes[id].ignore_note = true;
                self.invalidate_note(id);
            }
        }
    }

    /// Removes all notes and events. Port of `PlayState.KillNotes`.
    pub fn kill_notes(&mut self) {
        for id in self.active.clone() {
            self.invalidate_note(id);
        }
        self.unspawn.clear();
        self.event_notes.clear();
    }

    /// Applies the end-of-song penalty for notes that were never reached and
    /// runs the death check. Port of the first half of `PlayState.endSong`.
    /// Returns `true` when the player died.
    pub fn end_song(&mut self, song_length: f64) -> bool {
        if !self.starting_song {
            let limit = song_length - self.conductor.safe_zone_offset;
            let remaining: usize = self
                .active
                .iter()
                .chain(self.unspawn.iter())
                .filter(|&&id| self.notes[id].strum_time < limit)
                .count();
            for _ in 0..remaining {
                self.set_health(self.health - 0.05 * self.health_loss);
            }
            if self.do_death_check(false) {
                return true;
            }
        }
        self.ending_song = true;
        false
    }

    /// Port of `PlayState.doDeathCheck`. Returns `true` if the player just died.
    pub fn do_death_check(&mut self, skip_health_check: bool) -> bool {
        if ((skip_health_check && self.instakill_on_miss) || self.health <= 0.0)
            && !self.practice_mode
            && !self.is_dead
        {
            self.is_dead = true;
            self.boyfriend_stunned = true;
            self.events.push(GameEvent::Death);
            return true;
        }
        false
    }

    // ---------------------------------------------------------------- per-frame

    /// Advances the game by one frame.
    ///
    /// * `elapsed` - real time of the frame in seconds.
    /// * `audio_time` - current audio position in milliseconds, if the song audio
    ///   is playing. Used to keep the song clock from drifting.
    /// * `hold` - which lanes are currently held down (for sustains).
    ///
    /// Port of `PlayState.update` (without camera, HUD and scripting).
    pub fn update(&mut self, elapsed: f64, audio_time: Option<f64>, hold: [bool; LANES]) {
        // `super.update()` runs `Note.update` before anything else.
        self.update_note_flags();
        for strum in self.player_strums.iter_mut().chain(self.opponent_strums.iter_mut()) {
            strum.update(elapsed);
        }

        if self.health > MAX_HEALTH {
            self.set_health(MAX_HEALTH);
        }

        if self.started_countdown && !self.paused {
            self.conductor.advance(elapsed, self.playback_rate, audio_time);
        }

        if self.starting_song {
            if self.started_countdown && self.conductor.song_position >= self.conductor.offset {
                self.start_song();
            } else if !self.started_countdown {
                self.conductor.song_position = -self.conductor.crochet * 5.0 + self.conductor.offset;
            }
            self.emit_countdown_ticks();
        }

        self.do_death_check(false);

        // Spawn notes that are about to enter the screen.
        if let Some(&first) = self.unspawn.front() {
            let mut time = self.spawn_time * self.playback_rate;
            if self.song_speed < 1.0 {
                time /= self.song_speed;
            }
            if self.notes[first].mult_speed < 1.0 {
                time /= self.notes[first].mult_speed;
            }
            while let Some(&id) = self.unspawn.front() {
                if self.notes[id].strum_time - self.conductor.song_position >= time {
                    break;
                }
                self.unspawn.pop_front();
                self.notes[id].spawned = true;
                self.active.insert(0, id);
            }
        }

        if self.generated_music {
            if !self.in_cutscene {
                if !self.cpu_controlled {
                    self.keys_check(hold);
                }

                if !self.active.is_empty() {
                    if self.started_countdown {
                        self.process_active_notes();
                    } else {
                        for &id in &self.active {
                            self.notes[id].can_be_hit = false;
                            self.notes[id].was_good_hit = false;
                        }
                    }
                }
            }
            self.check_event_notes();
        }
    }

    /// Port of `Note.update` for every note on screen.
    fn update_note_flags(&mut self) {
        let pos = self.conductor.song_position;
        let safe = self.conductor.safe_zone_offset;
        for idx in 0..self.active.len() {
            let id = self.active[idx];
            let prev_hit = self.notes[self.notes[id].prev_note].was_good_hit;
            let n = &mut self.notes[id];
            if n.must_press {
                n.can_be_hit = n.strum_time > pos - safe * n.late_hit_mult
                    && n.strum_time < pos + safe * n.early_hit_mult;
                if n.strum_time < pos - safe && !n.was_good_hit {
                    n.too_late = true;
                }
            } else {
                n.can_be_hit = false;
                if !n.was_good_hit && n.strum_time <= pos && (!n.is_sustain_note || (prev_hit && !n.ignore_note)) {
                    n.was_good_hit = true;
                }
            }
        }
    }

    fn emit_countdown_ticks(&mut self) {
        while self.countdown_ticks_sent < 5 {
            let k = f64::from(self.countdown_ticks_sent);
            let due = self.conductor.offset - self.conductor.crochet * (4.0 - k);
            if self.conductor.song_position + 0.000_001 < due {
                break;
            }
            self.events.push(GameEvent::CountdownTick(self.countdown_ticks_sent));
            self.countdown_ticks_sent += 1;
        }
    }

    fn start_song(&mut self) {
        self.starting_song = false;
        self.events.push(GameEvent::StartSong);
        // `setSongTime(max(0, startOnTime - 500) + offset)`: the audio starts at zero.
        self.conductor.song_position = self.conductor.offset;
    }

    /// The hit / kill loop of `PlayState.update`.
    fn process_active_notes(&mut self) {
        let mut i = 0;
        while i < self.active.len() {
            let id = self.active[i];

            let (must_press, was_good_hit, hit_by_opponent, ignore, strum_time) = {
                let n = &self.notes[id];
                (n.must_press, n.was_good_hit, n.hit_by_opponent, n.ignore_note, n.strum_time)
            };

            if must_press {
                let n = &self.notes[id];
                if self.cpu_controlled
                    && !n.block_hit
                    && n.can_be_hit
                    && (n.is_sustain_note || n.strum_time <= self.conductor.song_position)
                {
                    self.good_note_hit(id);
                }
            } else if was_good_hit && !hit_by_opponent && !ignore {
                self.opponent_note_hit(id);
            }

            // Kill extremely late notes and cause misses.
            if self.conductor.song_position - strum_time > self.note_kill_offset {
                let (too_late, good, ignore_now) = {
                    let n = &self.notes[id];
                    (n.too_late, n.was_good_hit, n.ignore_note)
                };
                if must_press && !self.cpu_controlled && !ignore_now && !self.ending_song && (too_late || !good) {
                    self.note_miss(id);
                }
                self.invalidate_note(id);
            }

            if self.notes[id].alive {
                i += 1;
            }
        }
    }

    fn check_event_notes(&mut self) {
        while let Some(front) = self.event_notes.front() {
            if self.conductor.song_position < front.time {
                return;
            }
            let event = self.event_notes.pop_front().expect("front exists");
            self.events.push(GameEvent::Event(event));
        }
    }

    // -------------------------------------------------------------------- input

    /// A key / touch went down on `lane`. Port of `PlayState.keyPressed`.
    ///
    /// `audio_time` is the current audio position in milliseconds; using it for
    /// the hit time makes the judgement independent of the frame rate.
    pub fn key_pressed(&mut self, lane: Lane, audio_time: Option<f64>) {
        if self.cpu_controlled
            || self.paused
            || self.in_cutscene
            || lane >= LANES
            || !self.generated_music
            || self.ending_song
            || self.boyfriend_stunned
        {
            return;
        }

        // More accurate hit time for the ratings.
        let last_time = self.conductor.song_position;
        if self.conductor.song_position >= 0.0 {
            if let Some(audio) = audio_time {
                self.conductor.song_position = audio + self.conductor.offset;
            }
        }

        let mut candidates: Vec<NoteId> = self
            .active
            .iter()
            .copied()
            .filter(|&id| {
                let n = &self.notes[id];
                !self.strums_blocked[n.note_data]
                    && n.can_be_hit
                    && n.must_press
                    && !n.too_late
                    && !n.was_good_hit
                    && !n.block_hit
                    && !n.is_sustain_note
                    && n.note_data == lane
            })
            .collect();
        candidates.sort_by(|&a, &b| sort_hit_notes(&self.notes[a], &self.notes[b]));

        if let Some(&first) = candidates.first() {
            let mut funny = first;
            if let Some(&double) = candidates.get(1) {
                if self.notes[double].note_data == self.notes[funny].note_data {
                    if (self.notes[double].strum_time - self.notes[funny].strum_time).abs() < 1.0 {
                        // A note sitting exactly on top of the current one: remove it.
                        self.invalidate_note(double);
                    } else if self.notes[double].strum_time < self.notes[funny].strum_time {
                        funny = double;
                    }
                }
            }
            self.good_note_hit(funny);
        } else if self.settings.ghost_tapping {
            self.events.push(GameEvent::GhostTap { lane });
        } else {
            self.note_miss_press(lane);
        }

        if !self.keys_pressed.contains(&lane) {
            self.keys_pressed.push(lane);
        }

        self.conductor.song_position = last_time;

        if !self.strums_blocked[lane] && self.player_strums[lane].anim != StrumAnim::Confirm {
            self.player_strums[lane].play(StrumAnim::Pressed, false);
            self.player_strums[lane].reset_anim = 0.0;
        }
    }

    /// A key / touch went up on `lane`. Port of `PlayState.keyReleased`.
    pub fn key_released(&mut self, lane: Lane) {
        if self.cpu_controlled || !self.started_countdown || self.paused || lane >= LANES {
            return;
        }
        self.player_strums[lane].play(StrumAnim::Static, false);
        self.player_strums[lane].reset_anim = 0.0;
    }

    /// Hits sustain pieces that are being held. Port of `PlayState.keysCheck`.
    fn keys_check(&mut self, hold: [bool; LANES]) {
        if !(self.started_countdown && !self.in_cutscene && !self.boyfriend_stunned && self.generated_music) {
            return;
        }
        for id in self.active.clone() {
            if !self.notes[id].alive {
                continue;
            }
            let n = &self.notes[id];
            let mut can_hit = !self.strums_blocked[n.note_data]
                && n.can_be_hit
                && n.must_press
                && !n.too_late
                && !n.was_good_hit
                && !n.block_hit;
            if self.settings.guitar_hero_sustains {
                can_hit = can_hit && n.parent.map_or(false, |p| self.notes[p].was_good_hit);
            }
            if can_hit && n.is_sustain_note && hold[n.note_data] {
                self.good_note_hit(id);
            }
        }
    }

    // ------------------------------------------------------------ hit and miss

    fn note_hit_data(&self, id: NoteId) -> NoteHit {
        let n = &self.notes[id];
        NoteHit {
            note: id,
            lane: n.note_data,
            note_type: n.note_type.clone(),
            is_sustain: n.is_sustain_note,
            gf_note: n.gf_note,
            anim_suffix: n.anim_suffix.clone(),
            no_animation: n.no_animation,
        }
    }

    fn strum_play_anim(&mut self, is_opponent: bool, lane: Lane, time: f64) {
        let strum = &mut self.strums_mut(is_opponent)[lane];
        strum.play(StrumAnim::Confirm, true);
        strum.reset_anim = time;
    }

    /// The opponent plays a note. Port of `PlayState.opponentNoteHit`.
    fn opponent_note_hit(&mut self, id: NoteId) {
        let hit = self.note_hit_data(id);
        let lane = hit.lane;
        let is_sustain = hit.is_sustain;
        self.events.push(GameEvent::OpponentHit(hit));
        let reset = self.conductor.step_crochet * 1.25 / 1000.0 / self.playback_rate;
        self.strum_play_anim(true, lane, reset);
        self.notes[id].hit_by_opponent = true;
        if !is_sustain {
            self.invalidate_note(id);
        }
    }

    /// The player hits a note. Port of `PlayState.goodNoteHit`.
    pub fn good_note_hit(&mut self, id: NoteId) {
        if self.notes[id].was_good_hit {
            return;
        }
        if self.cpu_controlled && self.notes[id].ignore_note {
            return;
        }

        self.notes[id].was_good_hit = true;

        let hitsound_volume = self.settings.hitsound_volume;
        if hitsound_volume > 0.0 && !self.notes[id].hitsound_disabled {
            self.events.push(GameEvent::HitSound {
                sound: self.notes[id].hitsound.clone(),
                volume: hitsound_volume,
            });
        }

        let (hit_causes_miss, is_sustain, lane, hit_health) = {
            let n = &self.notes[id];
            (n.hit_causes_miss, n.is_sustain_note, n.note_data, n.hit_health)
        };

        if !hit_causes_miss {
            let hit = self.note_hit_data(id);
            self.events.push(GameEvent::PlayerHit(hit));

            if !self.cpu_controlled {
                self.player_strums[lane].play(StrumAnim::Confirm, true);
            } else {
                let reset = self.conductor.step_crochet * 1.25 / 1000.0 / self.playback_rate;
                self.strum_play_anim(false, lane, reset);
            }

            if !is_sustain {
                self.combo = (self.combo + 1).min(9999);
                self.pop_up_score(id);
            }

            // With guitar-hero sustains a held note counts as a single note.
            let gain_health = !(self.settings.guitar_hero_sustains && is_sustain);
            if gain_health {
                self.set_health(self.health + hit_health * self.health_gain);
            }
        } else {
            // Notes that count as a miss when hit (hurt notes).
            self.note_miss(id);
            if !self.notes[id].splash_disabled && !is_sustain {
                self.events.push(GameEvent::NoteSplash {
                    lane,
                    note_type: self.notes[id].note_type.clone(),
                });
            }
        }

        if !is_sustain {
            self.invalidate_note(id);
        }
    }

    /// Rating, score and accuracy of a hit. Port of `PlayState.popUpScore`.
    fn pop_up_score(&mut self, id: NoteId) {
        let (strum_time, lane, ratings_disabled, splash_disabled) = {
            let n = &self.notes[id];
            (n.strum_time, n.note_data, n.rating_disabled, n.splash_disabled)
        };
        let note_diff =
            (strum_time - self.conductor.song_position + f64::from(self.settings.rating_offset)).abs();

        let index = self.conductor.judge_note(&self.ratings, note_diff / self.playback_rate);
        let (name, image, mod_, score, splash) = {
            let r = &self.ratings[index];
            (r.name.clone(), r.image.clone(), r.rating_mod, r.score, r.note_splash)
        };

        self.total_notes_hit += mod_;
        self.notes[id].rating_mod = mod_;
        if !ratings_disabled {
            self.ratings[index].hits += 1;
        }
        self.notes[id].rating = name.clone();

        if splash && !splash_disabled {
            self.events.push(GameEvent::NoteSplash {
                lane,
                note_type: self.notes[id].note_type.clone(),
            });
        }

        if !self.cpu_controlled {
            self.song_score += score;
            if !ratings_disabled {
                self.song_hits += 1;
                self.total_played += 1;
                self.recalculate_rating(false);
            }
        }

        self.events.push(GameEvent::PopUp(PopUp {
            rating: name,
            image,
            score,
            combo: self.combo,
            lane,
            ms_diff: strum_time - self.conductor.song_position,
        }));
    }

    /// The player missed a note. Port of `PlayState.noteMiss`.
    fn note_miss(&mut self, id: NoteId) {
        // Remove duplicates of the missed note stacked on top of it.
        let (must_press, lane, sustain, time) = {
            let n = &self.notes[id];
            (n.must_press, n.note_data, n.is_sustain_note, n.strum_time)
        };
        let duplicates: Vec<NoteId> = self
            .active
            .iter()
            .copied()
            .filter(|&other| {
                let n = &self.notes[other];
                other != id
                    && must_press
                    && lane == n.note_data
                    && sustain == n.is_sustain_note
                    && (time - n.strum_time).abs() < 1.0
            })
            .collect();
        for dup in duplicates {
            self.invalidate_note(dup);
        }

        self.note_miss_common(lane, Some(id));
    }

    /// A key was pressed with no note to hit. Port of `PlayState.noteMissPress`.
    fn note_miss_press(&mut self, lane: Lane) {
        if self.settings.ghost_tapping {
            return;
        }
        self.note_miss_common(lane, None);
        self.events.push(GameEvent::MissSound);
    }

    /// Shared miss handling. Port of `PlayState.noteMissCommon`.
    fn note_miss_common(&mut self, direction: Lane, note: Option<NoteId>) {
        let mut subtract = self.press_miss_damage;
        if let Some(id) = note {
            subtract = self.notes[id].miss_health;
        }

        let guitar_hero = self.settings.guitar_hero_sustains;

        // Guitar hero sustains: missing the head of a hold fails the whole hold.
        if let Some(id) = note {
            if guitar_hero && self.notes[id].parent.is_none() {
                if !self.notes[id].tail.is_empty() {
                    let tail = self.notes[id].tail.clone();
                    for child in &tail {
                        let c = &mut self.notes[*child];
                        c.missed = true;
                        c.can_be_hit = false;
                        c.ignore_note = true;
                        c.too_late = true;
                    }
                    let n = &mut self.notes[id];
                    n.missed = true;
                    n.can_be_hit = false;
                    // You take more damage for longer sustains.
                    subtract *= (tail.len() + 1) as f64;
                }
                if self.notes[id].missed {
                    return;
                }
            }
            if guitar_hero && self.notes[id].parent.is_some() && self.notes[id].is_sustain_note {
                if self.notes[id].missed {
                    return;
                }
                let parent = self.notes[id].parent.expect("checked above");
                if self.notes[parent].was_good_hit && !self.notes[parent].tail.is_empty() {
                    let siblings = self.notes[parent].tail.clone();
                    for child in siblings {
                        if child != id {
                            let c = &mut self.notes[child];
                            c.missed = true;
                            c.can_be_hit = false;
                            c.ignore_note = true;
                            c.too_late = true;
                        }
                    }
                }
            }
        }

        if self.instakill_on_miss {
            self.do_death_check(true);
        }

        let last_combo = self.combo;
        self.combo = 0;

        self.set_health(self.health - subtract * self.health_loss);
        self.song_score -= 10;
        if !self.ending_song {
            self.song_misses += 1;
        }
        self.total_played += 1;
        self.recalculate_rating(true);

        let miss = {
            let n = note.map(|id| &self.notes[id]);
            NoteMiss {
                lane: direction,
                note,
                gf: n.map_or(false, |n| n.gf_note) || self.section_gf,
                no_miss_animation: n.map_or(false, |n| n.no_miss_animation),
                anim_suffix: n.map_or(String::new(), |n| n.anim_suffix.clone()),
                hurt_note: n.map_or(false, |n| n.hit_causes_miss),
                combo_before: last_combo,
            }
        };
        self.events.push(GameEvent::PlayerMiss(miss));
    }

    /// Removes a note from the field. Port of `PlayState.invalidateNote`.
    pub fn invalidate_note(&mut self, id: NoteId) {
        self.notes[id].alive = false;
        self.active.retain(|&other| other != id);
    }

    /// Accuracy and grade. Port of `PlayState.RecalculateRating`.
    pub fn recalculate_rating(&mut self, bad_hit: bool) {
        self.rating_name = "?".to_string();
        if self.total_played != 0 {
            self.rating_percent = (self.total_notes_hit / f64::from(self.total_played)).clamp(0.0, 1.0);
            self.rating_name = rating_name_for(self.rating_percent).to_string();
        }
        let hits = [
            self.ratings.first().map_or(0, |r| r.hits),
            self.ratings.get(1).map_or(0, |r| r.hits),
            self.ratings.get(2).map_or(0, |r| r.hits),
            self.ratings.get(3).map_or(0, |r| r.hits),
        ];
        self.rating_fc = full_combo_label(hits, self.song_misses).to_string();
        self.events.push(GameEvent::ScoreChanged { miss: bad_hit });
    }

    /// The text of the score line, as shown under the health bar.
    pub fn score_text(&self) -> String {
        let mut grade = self.rating_name.clone();
        if self.total_played != 0 {
            let percent = (self.rating_percent * 10_000.0).floor() / 100.0;
            grade.push_str(&format!(" ({percent}%) - {}", self.rating_fc));
        }
        if self.instakill_on_miss {
            format!("Score: {} | Rating: {}", self.song_score, grade)
        } else {
            format!("Score: {} | Misses: {} | Rating: {}", self.song_score, self.song_misses, grade)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chart::{ChartNote, Section};

    fn song(notes: Vec<(f64, i32, f64)>) -> Song {
        let chart_notes = notes
            .into_iter()
            .map(|(time, data, length)| ChartNote { time, data, length, note_type: String::new() })
            .collect();
        Song {
            song: "test".into(),
            notes: vec![Section {
                notes: chart_notes,
                section_beats: 4.0,
                must_hit_section: true,
                alt_anim: false,
                gf_section: false,
                bpm: None,
                change_bpm: false,
            }],
            events: vec![],
            bpm: 120.0,
            needs_voices: false,
            speed: 2.0,
            offset: 0.0,
            player1: "bf".into(),
            player2: "dad".into(),
            gf_version: "gf".into(),
            stage: None,
            format: "psych_v1".into(),
            game_over_char: None,
            game_over_sound: None,
            game_over_loop: None,
            game_over_end: None,
            disable_note_rgb: false,
            arrow_skin: None,
            splash_skin: None,
        }
    }

    /// Runs the field at 1 ms steps, pressing/holding keys according to `plan`.
    /// `plan(pos)` returns (lanes to press this tick, lanes held).
    fn run(field: &mut PlayField, until: f64, plan: impl Fn(f64) -> (Vec<Lane>, [bool; LANES])) {
        field.start_countdown();
        let mut prev_held = [false; LANES];
        while field.conductor.song_position < until {
            let pos = field.conductor.song_position;
            let (press, hold) = plan(pos);
            for lane in press {
                field.key_pressed(lane, None);
            }
            for lane in 0..LANES {
                if prev_held[lane] && !hold[lane] {
                    field.key_released(lane);
                }
            }
            prev_held = hold;
            field.update(0.001, None, hold);
        }
    }

    #[test]
    fn perfect_play_hits_everything_sick() {
        let s = song(vec![(1000.0, 0, 0.0), (1500.0, 1, 0.0), (2000.0, 3, 0.0), (2500.0, 2, 0.0)]);
        let mut field = PlayField::new(&s, &Settings::default());
        run(&mut field, 4000.0, |pos| {
            let mut presses = Vec::new();
            for (t, lane) in [(1000.0, 0), (1500.0, 1), (2000.0, 3), (2500.0, 2)] {
                if pos >= t && pos < t + 1.0 {
                    presses.push(lane);
                }
            }
            (presses, [false; LANES])
        });

        assert_eq!(field.song_misses, 0);
        assert_eq!(field.song_hits, 4);
        assert_eq!(field.combo, 4);
        assert_eq!(field.ratings[0].hits, 4, "all hits should be sick");
        assert_eq!(field.rating_percent, 1.0);
        assert_eq!(field.rating_fc, "SFC");
        assert_eq!(field.song_score, 4 * 350);
        assert!(field.health() > STARTING_HEALTH);
    }

    #[test]
    fn no_input_misses_every_player_note() {
        let s = song(vec![(1000.0, 0, 0.0), (1500.0, 1, 0.0), (2000.0, 2, 0.0)]);
        let mut field = PlayField::new(&s, &Settings::default());
        run(&mut field, 4000.0, |_| (vec![], [false; LANES]));

        assert_eq!(field.song_misses, 3);
        assert_eq!(field.combo, 0);
        assert!((field.health() - (STARTING_HEALTH - 0.3)).abs() < 1e-9, "health {}", field.health());
        assert_eq!(field.song_score, -30);
        assert_eq!(field.rating_fc, "SDCB");
        assert_eq!(field.active_count(), 0);
    }

    #[test]
    fn hit_windows_decide_the_rating() {
        // Hit each note with a different timing error.
        let s = song(vec![(1000.0, 0, 0.0), (2000.0, 1, 0.0), (3000.0, 2, 0.0), (4000.0, 3, 0.0)]);
        let mut field = PlayField::new(&s, &Settings::default());
        let offsets = [(1000.0 + 30.0, 0), (2000.0 - 80.0, 1), (3000.0 + 120.0, 2), (4000.0 - 150.0, 3)];
        run(&mut field, 6000.0, |pos| {
            let mut presses = Vec::new();
            for (t, lane) in offsets {
                if pos >= t && pos < t + 1.0 {
                    presses.push(lane);
                }
            }
            (presses, [false; LANES])
        });
        // sick (30ms), good (80ms), bad (120ms), shit (150ms)
        assert_eq!(field.ratings[0].hits, 1);
        assert_eq!(field.ratings[1].hits, 1);
        assert_eq!(field.ratings[2].hits, 1);
        assert_eq!(field.ratings[3].hits, 1);
        assert_eq!(field.song_misses, 0);
        assert_eq!(field.song_score, 350 + 200 + 100 + 50);
    }

    #[test]
    fn pressing_outside_the_window_is_a_ghost_tap() {
        let s = song(vec![(2000.0, 0, 0.0)]);
        let mut field = PlayField::new(&s, &Settings::default());
        // Press far too early with ghost tapping on (default): no penalty.
        run(&mut field, 1000.0, |pos| (if (500.0..501.0).contains(&pos) { vec![0] } else { vec![] }, [false; LANES]));
        assert_eq!(field.song_misses, 0);
        assert_eq!(field.health(), STARTING_HEALTH);
        assert_eq!(field.active_count(), 1);
    }

    #[test]
    fn ghost_tapping_off_penalizes_stray_presses() {
        let mut settings = Settings::default();
        settings.ghost_tapping = false;
        let s = song(vec![(5000.0, 0, 0.0)]);
        let mut field = PlayField::new(&s, &settings);
        run(&mut field, 1000.0, |pos| (if (500.0..501.0).contains(&pos) { vec![1] } else { vec![] }, [false; LANES]));
        assert_eq!(field.song_misses, 1);
        assert!((field.health() - (STARTING_HEALTH - 0.05)).abs() < 1e-9);
    }

    #[test]
    fn opponent_notes_are_played_by_the_game() {
        let s = song(vec![(1000.0, 4, 0.0), (1500.0, 6, 0.0)]);
        let mut field = PlayField::new(&s, &Settings::default());
        let mut opponent_hits = 0;
        field.start_countdown();
        while field.conductor.song_position < 3000.0 {
            field.update(0.001, None, [false; LANES]);
            for e in field.take_events() {
                if matches!(e, GameEvent::OpponentHit(_)) {
                    opponent_hits += 1;
                }
            }
        }
        assert_eq!(opponent_hits, 2);
        assert_eq!(field.song_misses, 0, "the player must not be punished for opponent notes");
    }

    #[test]
    fn sustain_is_scored_once_and_needs_holding() {
        // A 1000 ms hold on lane 0 starting at 1000 ms (120 bpm: step = 125 ms -> 8 pieces).
        let s = song(vec![(1000.0, 0, 1000.0)]);
        let mut field = PlayField::new(&s, &Settings::default());
        assert_eq!(field.note(0).tail.len(), 8);

        run(&mut field, 3500.0, |pos| {
            let press = if (1000.0..1001.0).contains(&pos) { vec![0] } else { vec![] };
            let held = pos >= 1000.0 && pos < 2100.0;
            (press, [held, false, false, false])
        });
        assert_eq!(field.song_misses, 0);
        assert_eq!(field.song_hits, 1, "only the head note is rated");
        assert_eq!(field.combo, 1);
    }

    #[test]
    fn releasing_a_sustain_early_breaks_the_combo() {
        let s = song(vec![(1000.0, 0, 1000.0)]);
        let mut field = PlayField::new(&s, &Settings::default());
        run(&mut field, 3500.0, |pos| {
            let press = if (1000.0..1001.0).contains(&pos) { vec![0] } else { vec![] };
            // Released after only 300 ms.
            let held = pos >= 1000.0 && pos < 1300.0;
            (press, [held, false, false, false])
        });
        assert_eq!(field.song_hits, 1);
        assert!(field.song_misses >= 1, "dropping the hold must count as a miss");
        assert_eq!(field.combo, 0);
    }

    #[test]
    fn botplay_never_misses_and_does_not_score() {
        let mut settings = Settings::default();
        settings.gameplay.botplay = true;
        let s = song(vec![(1000.0, 0, 0.0), (1200.0, 1, 500.0), (2500.0, 3, 0.0)]);
        let mut field = PlayField::new(&s, &settings);
        run(&mut field, 4000.0, |_| (vec![], [false; LANES]));
        assert_eq!(field.song_misses, 0);
        assert_eq!(field.song_score, 0, "botplay scores nothing");
        assert_eq!(field.active_count(), 0);
    }

    #[test]
    fn duplicate_notes_on_the_same_time_are_removed() {
        // Second note of the section is a duplicate of the first (same time/lane).
        let s = song(vec![(1000.0, 0, 0.0), (1000.0, 1, 0.0), (1000.0, 0, 0.0)]);
        let field = PlayField::new(&s, &Settings::default());
        assert_eq!(field.ghost_notes_cleared, 1);
        assert_eq!(field.pending_count(), 2);
    }

    #[test]
    fn countdown_then_song_start_events() {
        let s = song(vec![(1000.0, 0, 0.0)]);
        let mut field = PlayField::new(&s, &Settings::default());
        field.start_countdown();
        let mut ticks = Vec::new();
        let mut started_at = None;
        while field.conductor.song_position < 200.0 {
            field.update(0.001, None, [false; LANES]);
            for e in field.take_events() {
                match e {
                    GameEvent::CountdownTick(k) => ticks.push((k, field.conductor.song_position)),
                    GameEvent::StartSong => started_at = Some(field.conductor.song_position),
                    _ => {}
                }
            }
        }
        assert_eq!(ticks.iter().map(|t| t.0).collect::<Vec<_>>(), vec![0, 1, 2, 3, 4]);
        // 120 bpm -> crochet 500 ms; the countdown starts 5 crochets before the song.
        assert!((ticks[0].1 - (-2000.0)).abs() < 2.0, "{:?}", ticks);
        assert!((ticks[3].1 - (-500.0)).abs() < 2.0, "{:?}", ticks);
        assert!(started_at.is_some());
        assert!(!field.starting_song);
    }

    #[test]
    fn instakill_and_death() {
        let mut settings = Settings::default();
        settings.gameplay.instakill = true;
        let s = song(vec![(1000.0, 0, 0.0)]);
        let mut field = PlayField::new(&s, &settings);
        run(&mut field, 3000.0, |_| (vec![], [false; LANES]));
        assert!(field.is_dead);

        // Practice mode prevents dying.
        let mut settings = Settings::default();
        settings.gameplay.instakill = true;
        settings.gameplay.practice = true;
        let mut field = PlayField::new(&s, &settings);
        run(&mut field, 3000.0, |_| (vec![], [false; LANES]));
        assert!(!field.is_dead);
    }

    #[test]
    fn hurt_notes_are_ignored_but_punish_when_hit() {
        let mut s = song(vec![(1000.0, 0, 0.0), (2000.0, 1, 0.0)]);
        s.notes[0].notes[0].note_type = "Hurt Note".into();
        s.notes[0].notes[1].note_type = "Hurt Note".into();

        // Ignoring hurt notes is free.
        let mut field = PlayField::new(&s, &Settings::default());
        run(&mut field, 3500.0, |_| (vec![], [false; LANES]));
        assert_eq!(field.song_misses, 0);
        assert_eq!(field.health(), STARTING_HEALTH);

        // Hitting one hurts.
        let mut field = PlayField::new(&s, &Settings::default());
        run(&mut field, 3500.0, |pos| (if (1000.0..1001.0).contains(&pos) { vec![0] } else { vec![] }, [false; LANES]));
        assert_eq!(field.song_misses, 1);
        assert!((field.health() - (STARTING_HEALTH - 0.1)).abs() < 1e-9);
    }

    #[test]
    fn chart_events_fire_in_order_with_note_offset() {
        let mut settings = Settings::default();
        settings.note_offset = 25;
        let mut s = song(vec![(5000.0, 0, 0.0)]);
        s.events = vec![
            ChartEvent {
                time: 2000.0,
                events: vec![crate::chart::EventData { name: "B".into(), value1: "1".into(), value2: "".into() }],
            },
            ChartEvent {
                time: 1000.0,
                events: vec![crate::chart::EventData { name: "A".into(), value1: "".into(), value2: "".into() }],
            },
        ];
        let mut field = PlayField::new(&s, &settings);
        field.start_countdown();
        let mut seen = Vec::new();
        while field.conductor.song_position < 3000.0 {
            field.update(0.001, None, [false; LANES]);
            for e in field.take_events() {
                if let GameEvent::Event(ev) = e {
                    seen.push((ev.name, ev.time));
                }
            }
        }
        assert_eq!(seen, vec![("A".to_string(), 1025.0), ("B".to_string(), 2025.0)]);
    }

    #[test]
    fn health_is_capped_at_max() {
        let notes: Vec<(f64, i32, f64)> = (0..80).map(|i| (1000.0 + f64::from(i) * 200.0, i % 4, 0.0)).collect();
        let s = song(notes.clone());
        let mut field = PlayField::new(&s, &Settings::default());
        run(&mut field, 20_000.0, |pos| {
            let presses = notes
                .iter()
                .filter(|(t, _, _)| pos >= *t && pos < *t + 1.0)
                .map(|(_, l, _)| *l as usize)
                .collect();
            (presses, [false; LANES])
        });
        assert_eq!(field.song_misses, 0);
        assert!(field.health() <= MAX_HEALTH + 1e-9);
        assert!(field.health() > 1.9);
    }
}
