//! Hit judgement ratings and the end-of-song accuracy grade.

use crate::settings::Settings;

/// A timing judgement ("sick", "good", ...). Port of the Haxe `Rating` class.
#[derive(Debug, Clone, PartialEq)]
pub struct Rating {
    pub name: String,
    /// Image key used for the pop-up sprite.
    pub image: String,
    /// Maximum absolute timing error in milliseconds for this judgement.
    pub hit_window: f64,
    /// Contribution to the accuracy percentage (`1.0` = perfect).
    pub rating_mod: f64,
    pub score: i32,
    pub note_splash: bool,
    pub hits: u32,
}

impl Rating {
    pub fn new(name: &str, hit_window: f64) -> Self {
        Self {
            name: name.to_string(),
            image: name.to_string(),
            hit_window,
            rating_mod: 1.0,
            score: 350,
            note_splash: true,
            hits: 0,
        }
    }

    /// The default rating list, best first.
    ///
    /// The last rating ("shit") has no explicit window: [`judge_note`] returns
    /// it for anything slower than the second to last window.
    pub fn load_default(settings: &Settings) -> Vec<Rating> {
        let mut sick = Rating::new("sick", settings.sick_window);
        sick.rating_mod = 1.0;
        sick.score = 350;
        sick.note_splash = true;

        let mut good = Rating::new("good", settings.good_window);
        good.rating_mod = 0.67;
        good.score = 200;
        good.note_splash = false;

        let mut bad = Rating::new("bad", settings.bad_window);
        bad.rating_mod = 0.34;
        bad.score = 100;
        bad.note_splash = false;

        let mut shit = Rating::new("shit", 0.0);
        shit.rating_mod = 0.0;
        shit.score = 50;
        shit.note_splash = false;

        vec![sick, good, bad, shit]
    }
}

/// Picks the rating for a timing error. Port of `Conductor.judgeNote`.
///
/// Returns an index into `ratings`. The last window is skipped on purpose: it is
/// the catch-all judgement.
pub fn judge_note(ratings: &[Rating], diff: f64) -> usize {
    debug_assert!(!ratings.is_empty());
    for (i, rating) in ratings.iter().take(ratings.len().saturating_sub(1)).enumerate() {
        if diff <= rating.hit_window {
            return i;
        }
    }
    ratings.len() - 1
}

/// Accuracy grade names and their upper bounds. Port of `PlayState.ratingStuff`.
pub const RATING_STUFF: [(&str, f64); 10] = [
    ("You Suck!", 0.2),
    ("Shit", 0.4),
    ("Bad", 0.5),
    ("Bruh", 0.6),
    ("Meh", 0.69),
    ("Nice", 0.7),
    ("Good", 0.8),
    ("Great", 0.9),
    ("Sick!", 1.0),
    ("Perfect!!", 1.0),
];

/// Grade name for an accuracy percentage in `0.0..=1.0`.
pub fn rating_name_for(percent: f64) -> &'static str {
    let last = RATING_STUFF.len() - 1;
    if percent < 1.0 {
        for (name, limit) in RATING_STUFF.iter().take(last) {
            if percent < *limit {
                return name;
            }
        }
    }
    RATING_STUFF[last].0
}

/// Full-combo label. Port of `PlayState.fullComboFunction`.
///
/// `hits` are the hit counters of `[sick, good, bad, shit]`.
pub fn full_combo_label(hits: [u32; 4], misses: u32) -> &'static str {
    let [sicks, goods, bads, shits] = hits;
    if misses == 0 {
        if bads > 0 || shits > 0 {
            "FC"
        } else if goods > 0 {
            "GFC"
        } else if sicks > 0 {
            "SFC"
        } else {
            ""
        }
    } else if misses < 10 {
        "SDCB"
    } else {
        "Clear"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn judge_uses_windows_and_skips_last() {
        let r = Rating::load_default(&Settings::default());
        assert_eq!(r[judge_note(&r, 0.0)].name, "sick");
        assert_eq!(r[judge_note(&r, 45.0)].name, "sick");
        assert_eq!(r[judge_note(&r, 45.1)].name, "good");
        assert_eq!(r[judge_note(&r, 90.0)].name, "good");
        assert_eq!(r[judge_note(&r, 135.0)].name, "bad");
        assert_eq!(r[judge_note(&r, 135.1)].name, "shit");
        assert_eq!(r[judge_note(&r, 10_000.0)].name, "shit");
    }

    #[test]
    fn grade_names() {
        assert_eq!(rating_name_for(0.0), "You Suck!");
        assert_eq!(rating_name_for(0.45), "Bad");
        assert_eq!(rating_name_for(0.69), "Nice");
        assert_eq!(rating_name_for(0.95), "Sick!");
        assert_eq!(rating_name_for(1.0), "Perfect!!");
    }

    #[test]
    fn full_combo_labels() {
        assert_eq!(full_combo_label([10, 0, 0, 0], 0), "SFC");
        assert_eq!(full_combo_label([10, 1, 0, 0], 0), "GFC");
        assert_eq!(full_combo_label([10, 1, 1, 0], 0), "FC");
        assert_eq!(full_combo_label([10, 1, 1, 0], 3), "SDCB");
        assert_eq!(full_combo_label([10, 1, 1, 0], 10), "Clear");
        assert_eq!(full_combo_label([0, 0, 0, 0], 0), "");
    }
}
