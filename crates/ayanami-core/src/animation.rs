//! Frame based animation playback, a small port of `FlxAnimationController`.

use std::collections::HashMap;

/// A named animation: a list of atlas frame indices plus playback settings.
#[derive(Debug, Clone, PartialEq)]
pub struct Animation {
    pub frames: Vec<usize>,
    pub fps: f32,
    pub looped: bool,
}

/// Plays one animation at a time from a set of named animations.
#[derive(Debug, Clone, Default)]
pub struct Animator {
    animations: HashMap<String, Animation>,
    current: Option<String>,
    time: f32,
    finished: bool,
    paused: bool,
}

impl Animator {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add(&mut self, name: &str, animation: Animation) {
        self.animations.insert(name.to_string(), animation);
    }

    pub fn exists(&self, name: &str) -> bool {
        self.animations.get(name).map_or(false, |a| !a.frames.is_empty())
    }

    pub fn current_name(&self) -> Option<&str> {
        self.current.as_deref()
    }

    pub fn finished(&self) -> bool {
        self.finished
    }

    pub fn set_paused(&mut self, paused: bool) {
        self.paused = paused;
    }

    /// Starts an animation. Without `force`, restarting the running animation is
    /// ignored unless it already finished. Port of `FlxAnimationController.play`.
    pub fn play(&mut self, name: &str, force: bool) {
        if !self.exists(name) {
            return;
        }
        let same = self.current.as_deref() == Some(name);
        if !force && same && !self.finished {
            return;
        }
        self.current = Some(name.to_string());
        self.time = 0.0;
        self.finished = false;
    }

    /// Jumps to the end of the current animation.
    pub fn finish(&mut self) {
        if let Some(anim) = self.current.as_ref().and_then(|n| self.animations.get(n)) {
            self.time = anim.frames.len() as f32 / anim.fps.max(0.001);
            self.finished = !anim.looped;
        }
    }

    /// Advances time. `rate` scales playback (the song's playback rate).
    pub fn update(&mut self, elapsed: f32, rate: f32) {
        if self.paused || self.finished {
            return;
        }
        let Some(anim) = self.current.as_ref().and_then(|n| self.animations.get(n)) else { return };
        self.time += elapsed * rate;
        let duration = anim.frames.len() as f32 / anim.fps.max(0.001);
        if self.time >= duration {
            if anim.looped {
                self.time %= duration.max(f32::EPSILON);
            } else {
                self.time = duration;
                self.finished = true;
            }
        }
    }

    /// Atlas frame to draw right now.
    pub fn current_frame(&self) -> Option<usize> {
        let anim = self.animations.get(self.current.as_ref()?)?;
        if anim.frames.is_empty() {
            return None;
        }
        let idx = ((self.time * anim.fps) as usize).min(anim.frames.len() - 1);
        Some(anim.frames[idx])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn animator() -> Animator {
        let mut a = Animator::new();
        a.add("once", Animation { frames: vec![10, 11, 12], fps: 10.0, looped: false });
        a.add("loop", Animation { frames: vec![20, 21], fps: 10.0, looped: true });
        a
    }

    #[test]
    fn plays_through_and_finishes() {
        let mut a = animator();
        a.play("once", false);
        assert_eq!(a.current_frame(), Some(10));
        a.update(0.11, 1.0);
        assert_eq!(a.current_frame(), Some(11));
        a.update(0.5, 1.0);
        assert!(a.finished());
        assert_eq!(a.current_frame(), Some(12));
    }

    #[test]
    fn loops() {
        let mut a = animator();
        a.play("loop", false);
        a.update(0.25, 1.0);
        assert!(!a.finished());
        assert_eq!(a.current_frame(), Some(20));
    }

    #[test]
    fn play_without_force_does_not_restart() {
        let mut a = animator();
        a.play("once", false);
        a.update(0.15, 1.0);
        a.play("once", false);
        assert_eq!(a.current_frame(), Some(11));
        a.play("once", true);
        assert_eq!(a.current_frame(), Some(10));
        // Unknown animations are ignored.
        a.play("missing", true);
        assert_eq!(a.current_name(), Some("once"));
    }
}
