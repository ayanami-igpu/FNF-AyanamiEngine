//! Character definition files (`characters/*.json`) and their idle/sing logic.
//!
//! Port of the data and state machine part of `objects/Character.hx`.

use serde::Deserialize;

use crate::conductor::Conductor;

/// One animation entry of a character file.
#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct CharacterAnim {
    pub anim: String,
    /// Prefix of the atlas frames.
    pub name: String,
    #[serde(default = "default_fps")]
    pub fps: f32,
    #[serde(default, rename = "loop")]
    pub looped: bool,
    #[serde(default)]
    pub indices: Vec<usize>,
    #[serde(default)]
    pub offsets: Vec<f32>,
}

fn default_fps() -> f32 {
    24.0
}

fn default_scale() -> f32 {
    1.0
}

fn default_sing_duration() -> f32 {
    4.0
}

fn default_health_icon() -> String {
    "face".to_string()
}

fn default_position() -> Vec<f32> {
    vec![0.0, 0.0]
}

/// A parsed character file. Field names match the JSON.
#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct CharacterFile {
    pub animations: Vec<CharacterAnim>,
    /// Image key(s); several atlases may be joined with commas.
    pub image: String,
    #[serde(default = "default_scale")]
    pub scale: f32,
    #[serde(default = "default_sing_duration")]
    pub sing_duration: f32,
    #[serde(default = "default_health_icon")]
    pub healthicon: String,
    #[serde(default = "default_position")]
    pub position: Vec<f32>,
    #[serde(default = "default_position")]
    pub camera_position: Vec<f32>,
    #[serde(default)]
    pub flip_x: bool,
    #[serde(default)]
    pub no_antialiasing: bool,
    #[serde(default)]
    pub healthbar_colors: Vec<u8>,
    #[serde(default)]
    pub vocals_file: Option<String>,
}

impl CharacterFile {
    pub fn parse(json: &str) -> Result<CharacterFile, serde_json::Error> {
        serde_json::from_str(json)
    }

    /// Health bar colour as `[r, g, b]`, grey when unspecified.
    pub fn health_color(&self) -> [u8; 3] {
        if self.healthbar_colors.len() > 2 {
            [self.healthbar_colors[0], self.healthbar_colors[1], self.healthbar_colors[2]]
        } else {
            [161, 161, 161]
        }
    }

    pub fn position_xy(&self) -> (f32, f32) {
        (self.position.first().copied().unwrap_or(0.0), self.position.get(1).copied().unwrap_or(0.0))
    }

    pub fn camera_xy(&self) -> (f32, f32) {
        (self.camera_position.first().copied().unwrap_or(0.0), self.camera_position.get(1).copied().unwrap_or(0.0))
    }
}

/// Runtime state of a character (which pose it is in and when it returns to idle).
#[derive(Debug, Clone)]
pub struct CharacterState {
    pub sing_duration: f32,
    pub is_player: bool,
    pub dance_idle: bool,
    pub dance_every_num_beats: i32,
    pub has_miss_animations: bool,
    pub idle_suffix: String,
    pub hold_timer: f32,
    pub hey_timer: f32,
    pub special_anim: bool,
    pub stunned: bool,
    danced: bool,
    cur_anim: String,
    anim_names: Vec<String>,
}

impl CharacterState {
    /// Builds the state from a character file. Port of the relevant part of
    /// `Character.loadCharacterFile` and `Character.recalculateDanceIdle`.
    pub fn new(file: &CharacterFile, is_player: bool) -> Self {
        let anim_names: Vec<String> = file.animations.iter().map(|a| a.anim.clone()).collect();
        let has = |n: &str| anim_names.iter().any(|a| a == n);
        let dance_idle = has("danceLeft") && has("danceRight");
        Self {
            sing_duration: file.sing_duration,
            is_player,
            dance_idle,
            dance_every_num_beats: if dance_idle { 1 } else { 2 },
            has_miss_animations: has("singLEFTmiss") || has("singDOWNmiss") || has("singUPmiss") || has("singRIGHTmiss"),
            idle_suffix: String::new(),
            hold_timer: 0.0,
            hey_timer: 0.0,
            special_anim: false,
            stunned: false,
            danced: false,
            cur_anim: String::new(),
            anim_names,
        }
    }

    pub fn has_animation(&self, name: &str) -> bool {
        self.anim_names.iter().any(|a| a == name)
    }

    pub fn current_animation(&self) -> &str {
        &self.cur_anim
    }

    /// Switches to an animation. Port of `Character.playAnim`; returns the name
    /// that should actually be played, or `None` when the animation is unknown.
    pub fn play_anim(&mut self, name: &str, is_gf: bool) -> Option<String> {
        self.special_anim = false;
        if !self.has_animation(name) {
            return None;
        }
        self.cur_anim = name.to_string();
        if is_gf {
            match name {
                "singLEFT" => self.danced = true,
                "singRIGHT" => self.danced = false,
                "singUP" | "singDOWN" => self.danced = !self.danced,
                _ => {}
            }
        }
        Some(name.to_string())
    }

    /// Returns to the idle pose. Port of `Character.dance`; returns the
    /// animation to play.
    pub fn dance(&mut self, is_gf: bool) -> Option<String> {
        if self.special_anim {
            return None;
        }
        if self.dance_idle {
            self.danced = !self.danced;
            let name = format!("{}{}", if self.danced { "danceRight" } else { "danceLeft" }, self.idle_suffix);
            self.play_anim(&name, is_gf)
        } else {
            let name = format!("idle{}", self.idle_suffix);
            self.play_anim(&name, is_gf)
        }
    }

    /// Whether the character is currently singing (a `sing*` animation).
    pub fn is_singing(&self) -> bool {
        self.cur_anim.starts_with("sing")
    }

    /// Per-frame state machine of `Character.update`. `anim_finished` is the
    /// state of the running animation. Returns an animation to start, if any.
    pub fn update(
        &mut self,
        elapsed: f32,
        playback_rate: f32,
        anim_finished: bool,
        conductor: &Conductor,
        is_gf: bool,
    ) -> Option<String> {
        let mut play = None;

        if self.hey_timer > 0.0 {
            self.hey_timer -= elapsed * playback_rate;
            if self.hey_timer <= 0.0 {
                if self.special_anim && (self.cur_anim == "hey" || self.cur_anim == "cheer") {
                    self.special_anim = false;
                    play = self.dance(is_gf);
                }
                self.hey_timer = 0.0;
            }
        } else if self.special_anim && anim_finished {
            self.special_anim = false;
            play = self.dance(is_gf);
        } else if self.cur_anim.ends_with("miss") && anim_finished {
            play = self.dance(is_gf);
        }

        if self.is_singing() {
            self.hold_timer += elapsed;
        } else if self.is_player {
            self.hold_timer = 0.0;
        }

        // Opponents (and GF) return to idle on their own after singing for a while.
        let limit = conductor.step_crochet as f32 * (0.0011 / playback_rate) * self.sing_duration;
        if !self.is_player && self.hold_timer >= limit {
            play = self.dance(is_gf).or(play);
            self.hold_timer = 0.0;
        }

        // `x-loop` animations continue once `x` finished.
        let looping = format!("{}-loop", self.cur_anim);
        if anim_finished && self.has_animation(&looping) {
            play = self.play_anim(&looping, is_gf).or(play);
        }
        play
    }

    /// The player returns to idle once the hold time of a pose has passed.
    /// Port of `PlayState.playerDance`.
    pub fn player_dance(&mut self, conductor: &Conductor, playback_rate: f32, is_gf: bool) -> Option<String> {
        let limit = conductor.step_crochet as f32 * (0.0011 / playback_rate) * self.sing_duration;
        if self.hold_timer > limit && self.is_singing() && !self.cur_anim.ends_with("miss") {
            return self.dance(is_gf);
        }
        None
    }

    /// Dances on beat. Port of `PlayState.characterBopper` for one character.
    pub fn bop(&mut self, beat: i32, speed_multiplier: i32, is_gf: bool) -> Option<String> {
        let every = (self.dance_every_num_beats * speed_multiplier).max(1);
        if beat % every == 0 && !self.is_singing() && !self.stunned {
            return self.dance(is_gf);
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(anims: &[&str]) -> CharacterFile {
        let list = anims
            .iter()
            .map(|a| format!(r#"{{"anim":"{a}","name":"{a} x","fps":24,"loop":false,"indices":[],"offsets":[1,2]}}"#))
            .collect::<Vec<_>>()
            .join(",");
        CharacterFile::parse(&format!(
            r#"{{"image":"characters/X","animations":[{list}],"sing_duration":4,"healthbar_colors":[1,2,3]}}"#
        ))
        .unwrap()
    }

    #[test]
    fn parses_character_with_defaults() {
        let f = file(&["idle", "singLEFT"]);
        assert_eq!(f.scale, 1.0);
        assert_eq!(f.healthicon, "face");
        assert_eq!(f.health_color(), [1, 2, 3]);
        assert_eq!(f.animations[0].offsets, vec![1.0, 2.0]);
    }

    #[test]
    fn gf_style_dancing_alternates() {
        let f = file(&["danceLeft", "danceRight", "singLEFT"]);
        let mut c = CharacterState::new(&f, false);
        assert!(c.dance_idle);
        assert_eq!(c.dance_every_num_beats, 1);
        let first = c.dance(true).unwrap();
        let second = c.dance(true).unwrap();
        assert_ne!(first, second);
    }

    #[test]
    fn opponent_returns_to_idle_after_sing_duration() {
        let f = file(&["idle", "singLEFT"]);
        let mut c = CharacterState::new(&f, false);
        let mut conductor = Conductor::new();
        conductor.set_bpm(100.0);
        c.play_anim("singLEFT", false);
        let mut back = None;
        for _ in 0..200 {
            if let Some(a) = c.update(1.0 / 60.0, 1.0, false, &conductor, false) {
                back = Some(a);
                break;
            }
        }
        assert_eq!(back.as_deref(), Some("idle"));
    }

    #[test]
    fn bop_respects_singing_and_beat() {
        let f = file(&["idle", "singLEFT"]);
        let mut c = CharacterState::new(&f, true);
        assert_eq!(c.bop(2, 1, false).as_deref(), Some("idle"));
        assert_eq!(c.bop(3, 1, false), None);
        c.play_anim("singLEFT", false);
        assert_eq!(c.bop(4, 1, false), None);
    }
}
