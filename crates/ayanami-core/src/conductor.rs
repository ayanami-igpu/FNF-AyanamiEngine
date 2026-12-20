//! Song timing. Port of `backend/Conductor.hx` and the step/beat/section
//! tracking of `backend/MusicBeatState.hx`.
//!
//! All times are in milliseconds unless stated otherwise.

use crate::chart::{Section, Song};
use crate::rating::{judge_note, Rating};

/// A BPM change located on the step grid.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BpmChangeEvent {
    pub step_time: i32,
    pub song_time: f64,
    pub bpm: f64,
    pub step_crochet: f64,
}

/// Milliseconds per beat for a BPM.
#[inline]
pub fn calculate_crochet(bpm: f64) -> f64 {
    (60.0 / bpm) * 1000.0
}

/// The song clock and BPM map.
#[derive(Debug, Clone)]
pub struct Conductor {
    bpm: f64,
    /// Beat length in milliseconds.
    pub crochet: f64,
    /// Step (1/4 beat) length in milliseconds.
    pub step_crochet: f64,
    /// Current position in the song, in milliseconds. Negative during the countdown.
    pub song_position: f64,
    /// Audio offset of the song in milliseconds (already divided by the playback rate).
    pub offset: f64,
    /// Early/late hit window in milliseconds.
    pub safe_zone_offset: f64,
    pub bpm_change_map: Vec<BpmChangeEvent>,
}

impl Default for Conductor {
    fn default() -> Self {
        Self::new()
    }
}

impl Conductor {
    pub fn new() -> Self {
        let bpm = 100.0;
        let crochet = calculate_crochet(bpm);
        Self {
            bpm,
            crochet,
            step_crochet: crochet / 4.0,
            song_position: 0.0,
            offset: 0.0,
            safe_zone_offset: 0.0,
            bpm_change_map: Vec::new(),
        }
    }

    pub fn bpm(&self) -> f64 {
        self.bpm
    }

    /// Sets the BPM and updates the derived crochets. Port of `Conductor.set_bpm`.
    pub fn set_bpm(&mut self, bpm: f64) {
        self.bpm = bpm;
        self.crochet = calculate_crochet(bpm);
        self.step_crochet = self.crochet / 4.0;
    }

    /// Picks the rating for a timing error. Port of `Conductor.judgeNote`.
    pub fn judge_note(&self, ratings: &[Rating], diff: f64) -> usize {
        judge_note(ratings, diff)
    }

    fn base_event(&self) -> BpmChangeEvent {
        BpmChangeEvent {
            step_time: 0,
            song_time: 0.0,
            bpm: self.bpm,
            step_crochet: self.step_crochet,
        }
    }

    /// Length of a beat at the given song time.
    pub fn get_crochet_at_time(&self, time: f64) -> f64 {
        self.get_bpm_from_seconds(time).step_crochet * 4.0
    }

    /// The BPM change active at `time`.
    pub fn get_bpm_from_seconds(&self, time: f64) -> BpmChangeEvent {
        let mut last = self.base_event();
        for change in &self.bpm_change_map {
            if time >= change.song_time {
                last = *change;
            }
        }
        last
    }

    /// The BPM change active at `step`.
    pub fn get_bpm_from_step(&self, step: f64) -> BpmChangeEvent {
        let mut last = self.base_event();
        for change in &self.bpm_change_map {
            if f64::from(change.step_time) <= step {
                last = *change;
            }
        }
        last
    }

    /// Time in milliseconds of a beat position. Port of `Conductor.beatToSeconds`.
    pub fn beat_to_seconds(&self, beat: f64) -> f64 {
        let step = beat * 4.0;
        let last = self.get_bpm_from_step(step);
        last.song_time + ((step - f64::from(last.step_time)) / (last.bpm / 60.0) / 4.0) * 1000.0
    }

    /// Fractional step at `time`.
    pub fn get_step(&self, time: f64) -> f64 {
        let last = self.get_bpm_from_seconds(time);
        f64::from(last.step_time) + (time - last.song_time) / last.step_crochet
    }

    /// Step at `time` using the original (millisecond-floored) rounding.
    pub fn get_step_rounded(&self, time: f64) -> f64 {
        let last = self.get_bpm_from_seconds(time);
        f64::from(last.step_time) + (time - last.song_time).floor() / last.step_crochet
    }

    /// Fractional beat at `time`.
    pub fn get_beat(&self, time: f64) -> f64 {
        self.get_step(time) / 4.0
    }

    /// Whole beat at `time`.
    pub fn get_beat_rounded(&self, time: f64) -> i32 {
        (self.get_step_rounded(time) / 4.0).floor() as i32
    }

    /// Builds the BPM change map of a song. Port of `Conductor.mapBPMChanges`.
    pub fn map_bpm_changes(&mut self, song: &Song) {
        self.bpm_change_map.clear();

        let mut cur_bpm = song.bpm;
        let mut total_steps: i32 = 0;
        let mut total_pos: f64 = 0.0;
        for (i, section) in song.notes.iter().enumerate() {
            if section.change_bpm {
                if let Some(section_bpm) = section.bpm {
                    if section_bpm != cur_bpm {
                        cur_bpm = section_bpm;
                        self.bpm_change_map.push(BpmChangeEvent {
                            step_time: total_steps,
                            song_time: total_pos,
                            bpm: cur_bpm,
                            step_crochet: calculate_crochet(cur_bpm) / 4.0,
                        });
                    }
                }
            }

            let delta_steps = (song.section_beats(i) * 4.0).round() as i32;
            total_steps += delta_steps;
            total_pos += ((60.0 / cur_bpm) * 1000.0 / 4.0) * f64::from(delta_steps);
        }
    }

    /// Advances the song clock by `elapsed_seconds` of real time and eases it
    /// towards the audio position.
    ///
    /// Port of the clock handling at the top of `PlayState.update`: the clock
    /// runs freely between audio updates (which tick far less often than frames)
    /// and is pulled towards the real audio position to prevent drift. If the two
    /// disagree by more than a second the clock jumps instead.
    pub fn advance(&mut self, elapsed_seconds: f64, playback_rate: f64, audio_time: Option<f64>) {
        self.song_position += elapsed_seconds * 1000.0 * playback_rate;
        if self.song_position >= self.offset {
            if let Some(audio) = audio_time {
                let target = audio + self.offset;
                self.song_position = lerp(target, self.song_position, (-elapsed_seconds * 5.0).exp());
                let time_diff = (target - self.song_position).abs();
                if time_diff > 1000.0 * playback_rate {
                    self.song_position += 1000.0 * sign_of(time_diff);
                }
            }
        }
    }
}

/// Port of `FlxMath.lerp(a, b, ratio)` (`a + ratio * (b - a)`).
#[inline]
fn lerp(a: f64, b: f64, ratio: f64) -> f64 {
    a + ratio * (b - a)
}

/// Port of `FlxMath.signOf` for a non-negative magnitude.
#[inline]
fn sign_of(v: f64) -> f64 {
    if v < 0.0 {
        -1.0
    } else {
        1.0
    }
}

/// Discrete musical events produced by [`BeatTracker::update`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BeatEvent {
    Step(i32),
    Beat(i32),
    Section(i32),
}

/// Tracks the current step, beat and section. Port of the update logic in
/// `MusicBeatState`.
#[derive(Debug, Clone, Default)]
pub struct BeatTracker {
    pub cur_step: i32,
    pub cur_dec_step: f64,
    pub cur_beat: i32,
    pub cur_dec_beat: f64,
    pub cur_section: i32,
    steps_to_do: i32,
}

impl BeatTracker {
    pub fn new() -> Self {
        Self::default()
    }

    /// Resets to the start of the song.
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    fn beats_on_section(&self, sections: &[Section]) -> f64 {
        usize::try_from(self.cur_section)
            .ok()
            .and_then(|i| sections.get(i))
            .map_or(4.0, |s| s.section_beats)
    }

    /// Recomputes the position and returns the step/beat/section hits that
    /// happened since the previous call.
    pub fn update(&mut self, conductor: &Conductor, note_offset: f64, sections: &[Section]) -> Vec<BeatEvent> {
        let old_step = self.cur_step;

        let last = conductor.get_bpm_from_seconds(conductor.song_position);
        let shit = ((conductor.song_position - note_offset) - last.song_time) / last.step_crochet;
        self.cur_dec_step = f64::from(last.step_time) + shit;
        self.cur_step = last.step_time + shit.floor() as i32;
        self.cur_beat = self.cur_step.div_euclid(4);
        self.cur_dec_beat = self.cur_dec_step / 4.0;

        let mut events = Vec::new();
        if old_step != self.cur_step {
            if self.cur_step > 0 {
                events.push(BeatEvent::Step(self.cur_step));
                if self.cur_step % 4 == 0 {
                    events.push(BeatEvent::Beat(self.cur_beat));
                }
            }
            if !sections.is_empty() {
                if old_step < self.cur_step {
                    self.update_section(sections, &mut events);
                } else {
                    self.rollback_section(sections, &mut events);
                }
            }
        }
        events
    }

    fn update_section(&mut self, sections: &[Section], events: &mut Vec<BeatEvent>) {
        if self.steps_to_do < 1 {
            self.steps_to_do = (self.beats_on_section(sections) * 4.0).round() as i32;
        }
        while self.cur_step >= self.steps_to_do {
            self.cur_section += 1;
            let beats = self.beats_on_section(sections);
            self.steps_to_do += (beats * 4.0).round() as i32;
            events.push(BeatEvent::Section(self.cur_section));
        }
    }

    fn rollback_section(&mut self, sections: &[Section], events: &mut Vec<BeatEvent>) {
        if self.cur_step < 0 {
            return;
        }
        let last_section = self.cur_section;
        self.cur_section = 0;
        self.steps_to_do = 0;
        for _ in 0..sections.len() {
            self.steps_to_do += (self.beats_on_section(sections) * 4.0).round() as i32;
            if self.steps_to_do > self.cur_step {
                break;
            }
            self.cur_section += 1;
        }
        if self.cur_section > last_section {
            events.push(BeatEvent::Section(self.cur_section));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chart::Section;

    fn section(beats: f64, change_bpm: bool, bpm: Option<f64>) -> Section {
        Section {
            notes: vec![],
            section_beats: beats,
            must_hit_section: true,
            alt_anim: false,
            gf_section: false,
            bpm,
            change_bpm,
        }
    }

    fn song(bpm: f64, sections: Vec<Section>) -> Song {
        Song {
            song: "t".into(),
            notes: sections,
            events: vec![],
            bpm,
            needs_voices: false,
            speed: 1.0,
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

    #[test]
    fn crochet_math() {
        let mut c = Conductor::new();
        c.set_bpm(120.0);
        assert_eq!(c.crochet, 500.0);
        assert_eq!(c.step_crochet, 125.0);
    }

    #[test]
    fn bpm_map_and_time_conversion() {
        // 4 beats @100bpm (2400ms), then 4 beats @200bpm.
        let s = song(
            100.0,
            vec![section(4.0, false, None), section(4.0, true, Some(200.0)), section(4.0, false, None)],
        );
        let mut c = Conductor::new();
        c.set_bpm(s.bpm);
        c.map_bpm_changes(&s);

        assert_eq!(c.bpm_change_map.len(), 1);
        let change = c.bpm_change_map[0];
        assert_eq!(change.step_time, 16);
        assert!((change.song_time - 2400.0).abs() < 1e-9);
        assert!((change.step_crochet - 75.0).abs() < 1e-9);

        // Before the change: 150ms per step.
        assert!((c.get_step(1500.0) - 10.0).abs() < 1e-9);
        // 300ms after the change: 4 steps at 75ms.
        assert!((c.get_step(2700.0) - 20.0).abs() < 1e-9);
        // Round trip through beats.
        assert!((c.beat_to_seconds(4.0) - 2400.0).abs() < 1e-9);
        assert!((c.beat_to_seconds(6.0) - 3000.0).abs() < 1e-9);
        assert_eq!(c.get_beat_rounded(3000.0), 6);
    }

    #[test]
    fn clock_eases_towards_audio() {
        let mut c = Conductor::new();
        c.song_position = 1000.0;
        // Audio is 10ms ahead of the clock; clock moves forward ~16.7ms and is pulled towards audio.
        c.advance(1.0 / 60.0, 1.0, Some(1026.0));
        assert!(c.song_position > 1016.0 && c.song_position < 1026.0, "{}", c.song_position);

        // A huge desync snaps by one second towards... (original behaviour: += 1000 * sign).
        let mut c = Conductor::new();
        c.song_position = 0.0;
        c.advance(0.0, 1.0, Some(5000.0));
        assert!(c.song_position >= 1000.0);
    }

    #[test]
    fn beat_tracker_emits_steps_beats_sections() {
        let s = song(100.0, vec![section(4.0, false, None), section(4.0, false, None)]);
        let mut c = Conductor::new();
        c.set_bpm(100.0);
        c.map_bpm_changes(&s);
        let mut t = BeatTracker::new();

        // 2400ms = start of section 1 = step 16 = beat 4.
        c.song_position = 2400.0;
        let ev = t.update(&c, 0.0, &s.notes);
        assert!(ev.contains(&BeatEvent::Step(16)));
        assert!(ev.contains(&BeatEvent::Beat(4)));
        assert!(ev.contains(&BeatEvent::Section(1)));
        assert_eq!(t.cur_section, 1);

        // Going backwards rolls the section back without emitting a hit.
        c.song_position = 300.0;
        let ev = t.update(&c, 0.0, &s.notes);
        assert!(!ev.iter().any(|e| matches!(e, BeatEvent::Section(_))));
        assert_eq!(t.cur_section, 0);
    }
}
