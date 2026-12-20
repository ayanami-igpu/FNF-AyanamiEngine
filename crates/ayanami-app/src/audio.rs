//! Audio playback with `kira`.
//!
//! The song position of the instrumental track is the master clock of the game.
//! If no audio device is available (for example on a headless machine) every
//! call is a harmless no-op and the game keeps running on its own clock.

use std::collections::HashMap;
use std::io::Cursor;

use kira::sound::static_sound::{StaticSoundData, StaticSoundHandle};
use kira::sound::PlaybackState;
use kira::{AudioManager, AudioManagerSettings, DefaultBackend, Decibels, Tween};

/// Linear volume (`0.0..=1.0`) to decibels.
pub fn amplitude_to_db(amplitude: f32) -> Decibels {
    if amplitude <= 0.0001 {
        Decibels::SILENCE
    } else {
        Decibels(20.0 * amplitude.log10())
    }
}

pub struct Audio {
    manager: Option<AudioManager<DefaultBackend>>,
    inst: Option<StaticSoundHandle>,
    voices: Vec<StaticSoundHandle>,
    sfx: HashMap<String, StaticSoundData>,
    music_volume: f32,
}

impl Audio {
    pub fn new() -> Audio {
        let manager = match AudioManager::<DefaultBackend>::new(AudioManagerSettings::default()) {
            Ok(m) => Some(m),
            Err(e) => {
                log::warn!("audio disabled, no output device: {e}");
                None
            }
        };
        Audio { manager, inst: None, voices: Vec::new(), sfx: HashMap::new(), music_volume: 1.0 }
    }

    pub fn available(&self) -> bool {
        self.manager.is_some()
    }

    /// Decodes an in-memory audio file.
    pub fn decode(bytes: Vec<u8>) -> Option<StaticSoundData> {
        match StaticSoundData::from_cursor(Cursor::new(bytes)) {
            Ok(d) => Some(d),
            Err(e) => {
                log::warn!("could not decode audio: {e}");
                None
            }
        }
    }

    /// Starts the song from the beginning. `rate` changes tempo and pitch.
    pub fn start_song(&mut self, inst: StaticSoundData, voices: Vec<StaticSoundData>, rate: f64) {
        self.stop_song();
        let Some(manager) = self.manager.as_mut() else { return };
        let volume = amplitude_to_db(self.music_volume);
        self.inst = manager.play(inst.playback_rate(rate).volume(volume)).ok();
        for v in voices {
            if let Ok(h) = manager.play(v.playback_rate(rate).volume(volume)) {
                self.voices.push(h);
            }
        }
    }

    /// Position of the instrumental in milliseconds of *song* time, or `None`
    /// when it is not playing.
    pub fn song_position_ms(&self) -> Option<f64> {
        let inst = self.inst.as_ref()?;
        match inst.state() {
            PlaybackState::Playing => Some(inst.position() * 1000.0),
            _ => None,
        }
    }

    /// Whether the instrumental played to its end.
    pub fn song_finished(&self) -> bool {
        self.inst.as_ref().map_or(false, |i| i.state() == PlaybackState::Stopped)
    }

    pub fn pause_song(&mut self) {
        for h in self.inst.iter_mut().chain(self.voices.iter_mut()) {
            h.pause(Tween::default());
        }
    }

    pub fn resume_song(&mut self) {
        for h in self.inst.iter_mut().chain(self.voices.iter_mut()) {
            h.resume(Tween::default());
        }
    }

    pub fn stop_song(&mut self) {
        for h in self.inst.iter_mut().chain(self.voices.iter_mut()) {
            h.stop(Tween::default());
        }
        self.inst = None;
        self.voices.clear();
    }

    /// Mutes or restores the vocals (the original mutes them after a miss).
    pub fn set_voices_volume(&mut self, amplitude: f32) {
        let db = amplitude_to_db(amplitude * self.music_volume);
        for v in &mut self.voices {
            v.set_volume(db, Tween::default());
        }
    }

    /// Plays a short sound effect decoded from `bytes`. Decoded data is cached by `key`.
    pub fn play_sfx(&mut self, key: &str, bytes: impl FnOnce() -> Option<Vec<u8>>, volume: f32) {
        if self.manager.is_none() {
            return;
        }
        if !self.sfx.contains_key(key) {
            let Some(data) = bytes().and_then(Audio::decode) else { return };
            self.sfx.insert(key.to_string(), data);
        }
        if let (Some(manager), Some(data)) = (self.manager.as_mut(), self.sfx.get(key)) {
            let _ = manager.play(data.volume(amplitude_to_db(volume)));
        }
    }
}

impl Default for Audio {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn volume_conversion() {
        assert_eq!(amplitude_to_db(1.0).0, 0.0);
        assert!((amplitude_to_db(0.5).0 + 6.0206).abs() < 1e-3);
        assert_eq!(amplitude_to_db(0.0), Decibels::SILENCE);
        assert_eq!(amplitude_to_db(-3.0), Decibels::SILENCE);
    }

    #[test]
    fn missing_device_is_harmless() {
        // On a headless CI machine there may be no output device; nothing may panic.
        let mut audio = Audio::new();
        audio.stop_song();
        audio.pause_song();
        audio.set_voices_volume(0.0);
        assert!(audio.song_position_ms().is_none());
        audio.play_sfx("x", || None, 1.0);
    }
}
