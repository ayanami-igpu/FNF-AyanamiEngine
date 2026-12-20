//! Lane input from keyboards and touch screens.
//!
//! Pure logic with no dependency on the windowing library, so it is fully unit
//! tested. A lane counts as held while at least one key or finger is on it, and a
//! press / release is reported once per transition, not once per source.

use std::collections::HashMap;

use ayanami_core::gameplay::{Lane, LANES};

/// Splits the width of the screen into four equal columns and returns the lane
/// under `x`, where `x` is in `0.0..=1.0`.
pub fn lane_at(x: f32) -> Lane {
    ((x.clamp(0.0, 0.999_999) * LANES as f32) as usize).min(LANES - 1)
}

#[derive(Debug, Default)]
pub struct LaneInput {
    keys_down: [bool; LANES],
    /// Number of fingers currently on each lane.
    fingers: [u32; LANES],
    touches: HashMap<u64, Lane>,
    pressed: Vec<Lane>,
    released: Vec<Lane>,
}

impl LaneInput {
    pub fn new() -> Self {
        Self::default()
    }

    fn is_held(&self, lane: Lane) -> bool {
        self.keys_down[lane] || self.fingers[lane] > 0
    }

    /// Whether each lane is held right now (used for sustains).
    pub fn held(&self) -> [bool; LANES] {
        [self.is_held(0), self.is_held(1), self.is_held(2), self.is_held(3)]
    }

    pub fn key_down(&mut self, lane: Lane) {
        if lane >= LANES || self.keys_down[lane] {
            return; // ignore OS key repeat
        }
        let was_held = self.is_held(lane);
        self.keys_down[lane] = true;
        if !was_held {
            self.pressed.push(lane);
        }
    }

    pub fn key_up(&mut self, lane: Lane) {
        if lane >= LANES || !self.keys_down[lane] {
            return;
        }
        self.keys_down[lane] = false;
        if !self.is_held(lane) {
            self.released.push(lane);
        }
    }

    /// A finger touched the screen at horizontal position `x` (`0.0..=1.0`).
    pub fn touch_start(&mut self, id: u64, x: f32) {
        let lane = lane_at(x);
        if let Some(old) = self.touches.insert(id, lane) {
            // A repeated start for the same finger behaves like a move.
            self.fingers[old] = self.fingers[old].saturating_sub(1);
            if !self.is_held(old) {
                self.released.push(old);
            }
        }
        let was_held = self.is_held(lane);
        self.fingers[lane] += 1;
        if !was_held {
            self.pressed.push(lane);
        }
    }

    /// A finger moved. Sliding onto another lane releases the old one and
    /// presses the new one, like running a finger over keys.
    pub fn touch_move(&mut self, id: u64, x: f32) {
        let Some(&old) = self.touches.get(&id) else { return };
        let lane = lane_at(x);
        if lane != old {
            self.touch_start(id, x);
        }
    }

    pub fn touch_end(&mut self, id: u64) {
        let Some(lane) = self.touches.remove(&id) else { return };
        self.fingers[lane] = self.fingers[lane].saturating_sub(1);
        if !self.is_held(lane) {
            self.released.push(lane);
        }
    }

    /// Releases everything, e.g. when the window loses focus or the game pauses.
    pub fn release_all(&mut self) {
        for lane in 0..LANES {
            let held = self.is_held(lane);
            self.keys_down[lane] = false;
            self.fingers[lane] = 0;
            if held {
                self.released.push(lane);
            }
        }
        self.touches.clear();
    }

    /// Lanes pressed since the last call, in order.
    pub fn take_pressed(&mut self) -> Vec<Lane> {
        std::mem::take(&mut self.pressed)
    }

    /// Lanes released since the last call, in order.
    pub fn take_released(&mut self) -> Vec<Lane> {
        std::mem::take(&mut self.released)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn columns() {
        assert_eq!(lane_at(0.0), 0);
        assert_eq!(lane_at(0.24), 0);
        assert_eq!(lane_at(0.26), 1);
        assert_eq!(lane_at(0.51), 2);
        assert_eq!(lane_at(0.99), 3);
        assert_eq!(lane_at(1.0), 3);
        assert_eq!(lane_at(-5.0), 0);
        assert_eq!(lane_at(7.0), 3);
    }

    #[test]
    fn key_repeat_is_ignored() {
        let mut i = LaneInput::new();
        i.key_down(1);
        i.key_down(1);
        i.key_down(1);
        assert_eq!(i.take_pressed(), vec![1]);
        assert!(i.held()[1]);
        i.key_up(1);
        assert_eq!(i.take_released(), vec![1]);
        assert!(!i.held()[1]);
    }

    #[test]
    fn two_sources_on_one_lane_press_and_release_once() {
        let mut i = LaneInput::new();
        i.key_down(0);
        i.touch_start(7, 0.1); // also lane 0
        assert_eq!(i.take_pressed(), vec![0]);
        i.key_up(0);
        assert!(i.take_released().is_empty(), "the finger still holds the lane");
        i.touch_end(7);
        assert_eq!(i.take_released(), vec![0]);
    }

    #[test]
    fn multitouch_hits_several_lanes_at_once() {
        let mut i = LaneInput::new();
        i.touch_start(1, 0.1);
        i.touch_start(2, 0.9);
        assert_eq!(i.take_pressed(), vec![0, 3]);
        assert_eq!(i.held(), [true, false, false, true]);
    }

    #[test]
    fn sliding_a_finger_changes_lane() {
        let mut i = LaneInput::new();
        i.touch_start(1, 0.1);
        i.take_pressed();
        i.touch_move(1, 0.15); // same lane: nothing
        assert!(i.take_pressed().is_empty() && i.take_released().is_empty());
        i.touch_move(1, 0.6);
        assert_eq!(i.take_released(), vec![0]);
        assert_eq!(i.take_pressed(), vec![2]);
        i.touch_end(1);
        assert_eq!(i.take_released(), vec![2]);
    }

    #[test]
    fn release_all_clears_everything() {
        let mut i = LaneInput::new();
        i.key_down(2);
        i.touch_start(9, 0.8);
        i.take_pressed();
        i.release_all();
        let mut r = i.take_released();
        r.sort();
        assert_eq!(r, vec![2, 3]);
        assert_eq!(i.held(), [false; 4]);
        // Late events of a forgotten finger do nothing.
        i.touch_end(9);
        assert!(i.take_released().is_empty());
    }
}
