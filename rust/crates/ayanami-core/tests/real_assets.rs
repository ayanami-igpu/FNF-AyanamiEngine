//! Integration tests against the assets of the original engine.
//!
//! The asset folder is taken from `AYANAMI_ASSETS` and defaults to the location
//! of the original repository clone. When it does not exist the tests are
//! skipped, so the crate still tests cleanly on machines without the assets.

use std::fs;
use std::path::{Path, PathBuf};

use ayanami_core::character::CharacterFile;
use ayanami_core::gameplay::{GameEvent, PlayField, LANES};
use ayanami_core::paths::chart_path;
use ayanami_core::sparrow::Atlas;
use ayanami_core::stage::StageFile;
use ayanami_core::week::Week;
use ayanami_core::{Settings, Song};

fn assets_root() -> Option<PathBuf> {
    let root = std::env::var("AYANAMI_ASSETS")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("/home/claude/ayanami-igpu/fnf-ayanamiengine/assets"));
    root.is_dir().then_some(root)
}

fn files_with_extension(dir: &Path, ext: &str, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            files_with_extension(&path, ext, out);
        } else if path.extension().map_or(false, |e| e == ext) {
            out.push(path);
        }
    }
}

#[test]
fn every_base_game_chart_parses() {
    let Some(root) = assets_root() else { return };
    let mut files = Vec::new();
    files_with_extension(&root.join("base_game/shared/data"), "json", &mut files);
    // Chart files live in `data/<song>/<song>*.json`; skip other data files.
    let charts: Vec<_> = files
        .into_iter()
        .filter(|p| {
            let song = p.parent().and_then(|d| d.file_name()).and_then(|n| n.to_str()).unwrap_or("");
            p.file_name().and_then(|n| n.to_str()).map_or(false, |n| n.starts_with(song))
        })
        .collect();
    assert!(!charts.is_empty(), "no charts found");

    for path in &charts {
        let raw = fs::read_to_string(path).unwrap();
        let song = Song::parse(&raw).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        assert!(song.bpm > 0.0, "{}", path.display());
        assert!(!song.notes.is_empty(), "{}", path.display());
        for section in &song.notes {
            for note in &section.notes {
                assert!((0..8).contains(&note.data), "{}: lane {}", path.display(), note.data);
            }
        }
        // Building the note field must never panic either.
        let _ = PlayField::new(&song, &Settings::default());
    }
    eprintln!("parsed {} charts", charts.len());
}

#[test]
fn every_character_stage_and_week_parses() {
    let Some(root) = assets_root() else { return };

    let mut chars = Vec::new();
    files_with_extension(&root.join("shared/characters"), "json", &mut chars);
    files_with_extension(&root.join("base_game/shared/characters"), "json", &mut chars);
    for path in &chars {
        let raw = fs::read_to_string(path).unwrap();
        let c = CharacterFile::parse(&raw).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        assert!(!c.animations.is_empty(), "{}", path.display());
    }

    let mut stages = Vec::new();
    files_with_extension(&root.join("shared/stages"), "json", &mut stages);
    files_with_extension(&root.join("base_game/shared/stages"), "json", &mut stages);
    for path in &stages {
        StageFile::parse(&fs::read_to_string(path).unwrap()).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    }

    let mut weeks = Vec::new();
    files_with_extension(&root.join("base_game/shared/weeks"), "json", &mut weeks);
    for path in &weeks {
        let w = Week::parse(&fs::read_to_string(path).unwrap()).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        assert!(!w.songs.is_empty(), "{}", path.display());
    }
    eprintln!("parsed {} characters, {} stages, {} weeks", chars.len(), stages.len(), weeks.len());
}

#[test]
fn note_and_character_atlases_parse() {
    let Some(root) = assets_root() else { return };
    let mut atlases = Vec::new();
    files_with_extension(&root.join("shared/images"), "xml", &mut atlases);
    files_with_extension(&root.join("base_game/shared/images"), "xml", &mut atlases);
    assert!(!atlases.is_empty());
    let mut with_frames = 0;
    for path in &atlases {
        let raw = fs::read_to_string(path).unwrap();
        let atlas = Atlas::parse(&raw).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        if !atlas.frames.is_empty() {
            with_frames += 1;
        }
    }
    assert!(with_frames > 0);
    eprintln!("parsed {} atlases", atlases.len());
}

fn load_song(root: &Path, name: &str, difficulty: &str) -> Option<Song> {
    let path = root.join("base_game/shared").join(chart_path(name, difficulty));
    let raw = fs::read_to_string(path).ok()?;
    Song::parse(&raw).ok()
}

/// Plays a whole song. `perfect` presses and holds the player's notes on time.
fn play(song: &Song, settings: &Settings, perfect: bool) -> PlayField {
    let mut field = PlayField::new(song, settings);

    // Player note timeline: (time, lane, length).
    let mut taps: Vec<(f64, usize, f64)> = Vec::new();
    for s in &song.notes {
        for n in &s.notes {
            if (0..4).contains(&n.data) && n.note_type != "Hurt Note" {
                taps.push((n.time + f64::from(settings.note_offset), n.data as usize, n.length));
            }
        }
    }
    taps.sort_by(|a, b| a.0.total_cmp(&b.0));
    let end = taps.iter().map(|t| t.0 + t.2).fold(0.0, f64::max) + 3000.0;

    field.start_countdown();
    let mut held_until = [f64::MIN; LANES];
    let mut prev_held = [false; LANES];
    let mut next = 0;
    while field.conductor.song_position < end {
        let pos = field.conductor.song_position;
        if perfect {
            while next < taps.len() && taps[next].0 <= pos {
                let (t, lane, len) = taps[next];
                field.key_pressed(lane, None);
                held_until[lane] = held_until[lane].max(t + len);
                next += 1;
            }
        }
        let mut hold = [false; LANES];
        if perfect {
            for lane in 0..LANES {
                hold[lane] = pos < held_until[lane];
            }
        }
        for lane in 0..LANES {
            if prev_held[lane] && !hold[lane] {
                field.key_released(lane);
            }
        }
        prev_held = hold;
        field.update(0.001, None, hold);
        field.take_events();
    }
    field
}

#[test]
fn perfect_play_of_a_real_song_has_no_misses() {
    let Some(root) = assets_root() else { return };
    let Some(song) = load_song(&root, "bopeebo", "Hard").or_else(|| load_song(&root, "bopeebo", "Normal")) else { return };

    let mut settings = Settings::default();
    // Hit with a small deterministic delay so we sit well inside the sick window.
    settings.note_offset = 0;
    let field = play(&song, &settings, true);

    let expected = field.player_note_count();
    assert!(expected > 50, "chart looks too small: {expected}");
    assert_eq!(field.song_misses, 0, "perfect play must not miss ({} notes)", expected);
    assert_eq!(field.song_hits as usize, expected);
    assert_eq!(field.rating_percent, 1.0);
    assert_eq!(field.rating_fc, "SFC");
    assert!(!field.is_dead);
    eprintln!("bopeebo: {} notes, score {}", expected, field.song_score);
}

#[test]
fn ignoring_a_real_song_kills_the_player_and_reports_misses() {
    let Some(root) = assets_root() else { return };
    let Some(song) = load_song(&root, "bopeebo", "Hard").or_else(|| load_song(&root, "bopeebo", "Normal")) else { return };

    let settings = Settings::default();
    let mut field = play(&song, &settings, false);
    let expected = field.player_note_count();
    assert_eq!(field.song_misses as usize, expected);
    assert!(field.is_dead || field.health() <= 0.0, "health {}", field.health());
    assert!(field.take_events().iter().all(|e| !matches!(e, GameEvent::PlayerHit(_))));
}

#[test]
fn botplay_clears_a_real_song_without_scoring() {
    let Some(root) = assets_root() else { return };
    let Some(song) = load_song(&root, "bopeebo", "Normal") else { return };
    let mut settings = Settings::default();
    settings.gameplay.botplay = true;
    let field = play(&song, &settings, false);
    assert_eq!(field.song_misses, 0);
    assert_eq!(field.song_score, 0);
    assert!(!field.is_dead);
}
