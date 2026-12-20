//! Player-facing options.
//!
//! Mirrors the subset of the Haxe `ClientPrefs.data` / gameplay-changer values
//! that influence gameplay. Everything has a serde default so older or partial
//! save files keep loading.

use serde::{Deserialize, Serialize};

/// How the chart scroll speed is derived (`scrolltype` gameplay changer).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum ScrollType {
    /// `chart speed * scroll speed`.
    #[default]
    Multiplicative,
    /// `scroll speed`, ignoring the chart speed.
    Constant,
}

/// Gameplay changers (the "Gameplay Changers" menu in the original engine).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GameplayModifiers {
    pub scroll_speed: f64,
    pub scroll_type: ScrollType,
    /// Playback rate of the song (1.0 = normal speed).
    pub song_speed: f64,
    pub health_gain: f64,
    pub health_loss: f64,
    /// Any miss kills the player immediately.
    pub instakill: bool,
    /// The player cannot die and scores are not saved.
    pub practice: bool,
    /// The game plays the player's side automatically.
    pub botplay: bool,
}

impl Default for GameplayModifiers {
    fn default() -> Self {
        Self {
            scroll_speed: 1.0,
            scroll_type: ScrollType::Multiplicative,
            song_speed: 1.0,
            health_gain: 1.0,
            health_loss: 1.0,
            instakill: false,
            practice: false,
            botplay: false,
        }
    }
}

/// Gameplay-relevant client preferences.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub down_scroll: bool,
    pub middle_scroll: bool,
    /// Show the opponent's strums.
    pub opponent_strums: bool,
    /// When enabled, pressing a key without a note in range does not count as a miss.
    pub ghost_tapping: bool,
    /// Global note offset in milliseconds (audio latency calibration).
    pub note_offset: i32,
    /// Rating offset in milliseconds.
    pub rating_offset: i32,
    /// Hit windows in milliseconds.
    pub sick_window: f64,
    pub good_window: f64,
    pub bad_window: f64,
    /// Late hit window of a note, expressed in 60 FPS frames.
    pub safe_frames: f64,
    /// Sustains must be started by hitting their head note.
    pub guitar_hero_sustains: bool,
    /// Hitsound volume in `0.0..=1.0` (0 disables the hitsound).
    pub hitsound_volume: f64,
    pub combo_stacking: bool,
    pub hide_hud: bool,
    pub score_zoom: bool,
    pub cam_zooms: bool,
    pub health_bar_alpha: f64,
    pub splash_alpha: f64,
    pub no_reset: bool,
    pub flashing: bool,
    pub antialiasing: bool,
    pub framerate: u32,
    /// Opacity of the on-screen touch lanes on mobile.
    pub touch_lane_alpha: f64,
    pub gameplay: GameplayModifiers,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            down_scroll: false,
            middle_scroll: false,
            opponent_strums: true,
            ghost_tapping: true,
            note_offset: 0,
            rating_offset: 0,
            sick_window: 45.0,
            good_window: 90.0,
            bad_window: 135.0,
            safe_frames: 10.0,
            guitar_hero_sustains: true,
            hitsound_volume: 0.0,
            combo_stacking: true,
            hide_hud: false,
            score_zoom: true,
            cam_zooms: true,
            health_bar_alpha: 1.0,
            splash_alpha: 0.6,
            no_reset: false,
            flashing: true,
            antialiasing: true,
            framerate: 60,
            touch_lane_alpha: 0.35,
            gameplay: GameplayModifiers::default(),
        }
    }
}

impl Settings {
    /// Late/early hit window (ms) for a note, scaled by the playback rate.
    ///
    /// Port of `Conductor.safeZoneOffset = (safeFrames / 60) * 1000 * playbackRate`.
    pub fn safe_zone_offset(&self, playback_rate: f64) -> f64 {
        (self.safe_frames / 60.0) * 1000.0 * playback_rate
    }

    /// Scroll speed used by the note field for a chart with the given speed.
    ///
    /// Port of the `scrolltype` switch in `PlayState.generateSong`.
    pub fn song_scroll_speed(&self, chart_speed: f64) -> f64 {
        match self.gameplay.scroll_type {
            ScrollType::Multiplicative => chart_speed * self.gameplay.scroll_speed,
            ScrollType::Constant => self.gameplay.scroll_speed,
        }
    }

    /// Parses settings from JSON, falling back to defaults for missing fields.
    pub fn from_json(text: &str) -> Result<Self, serde_json::Error> {
        serde_json::from_str(text)
    }

    /// Serializes the settings to pretty JSON.
    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_else(|_| "{}".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_match_original_engine() {
        let s = Settings::default();
        assert_eq!((s.sick_window, s.good_window, s.bad_window), (45.0, 90.0, 135.0));
        assert!((s.safe_zone_offset(1.0) - 166.666_666_666_666_66).abs() < 1e-9);
        assert!(s.ghost_tapping && s.guitar_hero_sustains && s.opponent_strums);
    }

    #[test]
    fn scroll_speed_modes() {
        let mut s = Settings::default();
        s.gameplay.scroll_speed = 2.0;
        assert_eq!(s.song_scroll_speed(1.5), 3.0);
        s.gameplay.scroll_type = ScrollType::Constant;
        assert_eq!(s.song_scroll_speed(1.5), 2.0);
    }

    #[test]
    fn partial_json_uses_defaults() {
        let s = Settings::from_json(r#"{ "down_scroll": true, "gameplay": { "botplay": true } }"#).unwrap();
        assert!(s.down_scroll && s.gameplay.botplay);
        assert_eq!(s.sick_window, 45.0);
        assert_eq!(s.gameplay.scroll_speed, 1.0);
    }
}
