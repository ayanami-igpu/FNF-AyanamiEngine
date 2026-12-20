//! Song chart model and parser.
//!
//! Port of the Haxe `backend/Song.hx` (`SwagSong`, `SwagSection`, `Song.convert`,
//! `Song.parseJSON`). Charts are dynamically typed JSON in the original engine
//! (notes are heterogeneous arrays), so parsing goes through
//! [`serde_json::Value`] and produces strongly typed structures.
//!
//! Note column convention after parsing: `data` is `0..=3` for the **player**
//! and `4..=7` for the **opponent**, independent of `mustHitSection`.

use std::fmt;

use serde_json::Value;

/// Note types addressable by index. Used by charts from older engine versions
/// that store the note type as a number.
pub const DEFAULT_NOTE_TYPES: [&str; 6] = [
    "",
    "Alt Animation",
    "Hey!",
    "Hurt Note",
    "GF Sing",
    "No Animation",
];

/// Error returned when a chart cannot be parsed.
#[derive(Debug)]
pub enum ChartError {
    Json(serde_json::Error),
    Invalid(String),
}

impl fmt::Display for ChartError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ChartError::Json(e) => write!(f, "invalid chart JSON: {e}"),
            ChartError::Invalid(msg) => write!(f, "invalid chart: {msg}"),
        }
    }
}

impl std::error::Error for ChartError {}

impl From<serde_json::Error> for ChartError {
    fn from(e: serde_json::Error) -> Self {
        ChartError::Json(e)
    }
}

/// A single note of a section: `[time, data, length, type]` in the JSON file.
#[derive(Debug, Clone, PartialEq)]
pub struct ChartNote {
    /// Hit time in milliseconds from the start of the song.
    pub time: f64,
    /// Column: `0..=3` player, `4..=7` opponent.
    pub data: i32,
    /// Sustain length in milliseconds (`0` for a tap note).
    pub length: f64,
    /// Note type name (empty for a regular note).
    pub note_type: String,
}

/// One event inside an event group.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EventData {
    pub name: String,
    pub value1: String,
    pub value2: String,
}

/// Events that trigger at the same time.
#[derive(Debug, Clone, PartialEq)]
pub struct ChartEvent {
    pub time: f64,
    pub events: Vec<EventData>,
}

/// A chart section (usually one measure). Port of `SwagSection`.
#[derive(Debug, Clone, PartialEq)]
pub struct Section {
    pub notes: Vec<ChartNote>,
    /// Length of the section in beats (`4` for a normal measure).
    pub section_beats: f64,
    /// The camera focuses on the player during this section.
    pub must_hit_section: bool,
    pub alt_anim: bool,
    /// The camera focuses on, and notes are sung by, the girlfriend.
    pub gf_section: bool,
    pub bpm: Option<f64>,
    pub change_bpm: bool,
}

/// A parsed song chart. Port of `SwagSong`.
#[derive(Debug, Clone, PartialEq)]
pub struct Song {
    pub song: String,
    pub notes: Vec<Section>,
    pub events: Vec<ChartEvent>,
    pub bpm: f64,
    pub needs_voices: bool,
    pub speed: f64,
    /// Audio offset in milliseconds.
    pub offset: f64,
    pub player1: String,
    pub player2: String,
    pub gf_version: String,
    pub stage: Option<String>,
    pub format: String,
    pub game_over_char: Option<String>,
    pub game_over_sound: Option<String>,
    pub game_over_loop: Option<String>,
    pub game_over_end: Option<String>,
    pub disable_note_rgb: bool,
    pub arrow_skin: Option<String>,
    pub splash_skin: Option<String>,
}

/// Intermediate section used while converting legacy charts.
struct RawSection {
    notes: Vec<Vec<Value>>,
    section_beats: Option<f64>,
    must_hit_section: bool,
    alt_anim: bool,
    gf_section: bool,
    bpm: Option<f64>,
    change_bpm: bool,
}

fn num(v: Option<&Value>) -> Option<f64> {
    v.and_then(Value::as_f64).filter(|n| !n.is_nan())
}

fn text(v: Option<&Value>) -> String {
    match v {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => match n.as_f64() {
            Some(f) if f.fract() == 0.0 && f.abs() < 1e15 => format!("{}", f as i64),
            _ => n.to_string(),
        },
        Some(Value::Bool(b)) => b.to_string(),
        _ => String::new(),
    }
}

fn opt_string(obj: &serde_json::Map<String, Value>, key: &str) -> Option<String> {
    obj.get(key).and_then(Value::as_str).map(str::to_string)
}

fn parse_raw_section(v: &Value) -> RawSection {
    let notes = v
        .get("sectionNotes")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|n| n.as_array().cloned())
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    RawSection {
        notes,
        section_beats: num(v.get("sectionBeats")),
        must_hit_section: v.get("mustHitSection").and_then(Value::as_bool).unwrap_or(false),
        alt_anim: v.get("altAnim").and_then(Value::as_bool).unwrap_or(false),
        gf_section: v.get("gfSection").and_then(Value::as_bool).unwrap_or(false),
        bpm: num(v.get("bpm")),
        change_bpm: v.get("changeBPM").and_then(Value::as_bool).unwrap_or(false),
    }
}

fn note_type_from(v: Option<&Value>) -> String {
    match v {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => n
            .as_f64()
            .filter(|f| *f >= 0.0)
            .and_then(|f| DEFAULT_NOTE_TYPES.get(f as usize))
            .map(|s| s.to_string())
            .unwrap_or_default(),
        _ => String::new(),
    }
}

fn to_chart_note(n: &[Value]) -> Option<ChartNote> {
    let time = num(n.first())?;
    let data = num(n.get(1))?;
    Some(ChartNote {
        time,
        data: data as i32,
        length: num(n.get(2)).unwrap_or(0.0),
        note_type: note_type_from(n.get(3)),
    })
}

fn parse_events(v: &Value) -> Vec<ChartEvent> {
    let Some(arr) = v.as_array() else { return Vec::new() };
    arr.iter()
        .filter_map(|entry| {
            let entry = entry.as_array()?;
            let time = num(entry.first())?;
            let events = entry
                .get(1)?
                .as_array()?
                .iter()
                .filter_map(|e| {
                    let e = e.as_array()?;
                    Some(EventData {
                        name: text(e.first()),
                        value1: text(e.get(1)),
                        value2: text(e.get(2)),
                    })
                })
                .collect();
            Some(ChartEvent { time, events })
        })
        .collect()
}

impl Song {
    /// Parses a chart JSON string, converting charts from older formats to
    /// `psych_v1`. Port of `Song.parseJSON`.
    pub fn parse(raw: &str) -> Result<Song, ChartError> {
        let mut root: Value = serde_json::from_str(raw)?;

        // Older charts wrap everything in a `"song"` object.
        if let Some(inner) = root.get("song") {
            if inner.is_object() {
                root = inner.clone();
            }
        }

        let obj = root
            .as_object()
            .ok_or_else(|| ChartError::Invalid("chart root is not an object".into()))?;

        let mut format = opt_string(obj, "format").unwrap_or_else(|| "unknown".to_string());

        let mut sections: Vec<RawSection> = obj
            .get("notes")
            .and_then(Value::as_array)
            .map(|a| a.iter().map(parse_raw_section).collect())
            .unwrap_or_default();

        let mut events = match obj.get("events") {
            Some(v) if !v.is_null() => parse_events(v),
            _ => Vec::new(),
        };

        if !format.starts_with("psych_v1") {
            log::info!("converting chart with format {format} to psych_v1");
            format = "psych_v1_convert".to_string();
            Self::convert(obj, &mut sections, &mut events);
        } else {
            for sec in &mut sections {
                if sec.section_beats.is_none() {
                    sec.section_beats = Some(4.0);
                }
            }
        }

        let notes = sections
            .into_iter()
            .map(|s| Section {
                notes: s.notes.iter().filter_map(|n| to_chart_note(n)).collect(),
                section_beats: s.section_beats.unwrap_or(4.0),
                must_hit_section: s.must_hit_section,
                alt_anim: s.alt_anim,
                gf_section: s.gf_section,
                bpm: s.bpm,
                change_bpm: s.change_bpm,
            })
            .collect();

        Ok(Song {
            song: opt_string(obj, "song").unwrap_or_default(),
            notes,
            events,
            bpm: num(obj.get("bpm")).unwrap_or(100.0),
            needs_voices: obj.get("needsVoices").and_then(Value::as_bool).unwrap_or(true),
            speed: num(obj.get("speed")).unwrap_or(1.0),
            offset: num(obj.get("offset")).unwrap_or(0.0),
            player1: opt_string(obj, "player1").unwrap_or_else(|| "bf".into()),
            player2: opt_string(obj, "player2").unwrap_or_else(|| "dad".into()),
            gf_version: opt_string(obj, "gfVersion")
                .or_else(|| opt_string(obj, "player3"))
                .unwrap_or_else(|| "gf".into()),
            stage: opt_string(obj, "stage"),
            format,
            game_over_char: opt_string(obj, "gameOverChar"),
            game_over_sound: opt_string(obj, "gameOverSound"),
            game_over_loop: opt_string(obj, "gameOverLoop"),
            game_over_end: opt_string(obj, "gameOverEnd"),
            disable_note_rgb: obj.get("disableNoteRGB").and_then(Value::as_bool).unwrap_or(false),
            arrow_skin: opt_string(obj, "arrowSkin"),
            splash_skin: opt_string(obj, "splashSkin"),
        })
    }

    /// Port of `Song.convert`: legacy chart -> `psych_v1` conventions.
    fn convert(
        obj: &serde_json::Map<String, Value>,
        sections: &mut [RawSection],
        events: &mut Vec<ChartEvent>,
    ) {
        // Charts without an events list stored events as notes with a negative column.
        let events_missing = obj.get("events").map_or(true, Value::is_null);
        if events_missing {
            for sec in sections.iter_mut() {
                let mut i = 0;
                while i < sec.notes.len() {
                    let is_event = num(sec.notes[i].get(1)).map_or(false, |d| d < 0.0);
                    if is_event {
                        let note = sec.notes.remove(i);
                        events.push(ChartEvent {
                            time: num(note.first()).unwrap_or(0.0),
                            events: vec![EventData {
                                name: text(note.get(2)),
                                value1: text(note.get(3)),
                                value2: text(note.get(4)),
                            }],
                        });
                    } else {
                        i += 1;
                    }
                }
            }
        }

        for sec in sections.iter_mut() {
            if sec.section_beats.is_none() {
                sec.section_beats = Some(4.0);
            }
            let must_hit = sec.must_hit_section;
            for note in &mut sec.notes {
                let Some(data) = num(note.get(1)) else { continue };
                // Old charts: columns 0..=3 belong to the side of `mustHitSection`.
                let gotta_hit = if data < 4.0 { must_hit } else { !must_hit };
                let column = (data % 4.0) + if gotta_hit { 0.0 } else { 4.0 };
                note[1] = Value::from(column);
            }
        }
    }

    /// Length of a section in beats (`4` when the section does not exist).
    pub fn section_beats(&self, index: usize) -> f64 {
        self.notes.get(index).map_or(4.0, |s| s.section_beats)
    }

    /// Total number of notes (excluding sustain pieces).
    pub fn note_count(&self) -> usize {
        self.notes.iter().map(|s| s.notes.len()).sum()
    }

    /// Stage to use for this song. Port of `StageData.loadDirectory` /
    /// `StageData.vanillaSongStage`.
    pub fn stage_name(&self, song_path_name: &str) -> String {
        if let Some(stage) = &self.stage {
            return stage.clone();
        }
        vanilla_song_stage(song_path_name).to_string()
    }
}

/// Default stage of the base game songs. Port of `StageData.vanillaSongStage`.
pub fn vanilla_song_stage(song_name: &str) -> &'static str {
    match song_name {
        "spookeez" | "south" | "monster" => "spooky",
        "pico" | "blammed" | "philly" | "philly-nice" => "philly",
        "milf" | "satin-panties" | "high" => "limo",
        "cocoa" | "eggnog" => "mall",
        "winter-horrorland" => "mallEvil",
        "senpai" | "roses" => "school",
        "thorns" => "schoolEvil",
        "ugh" | "guns" | "stress" => "tank",
        _ => "stage",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_modern_chart_with_missing_type_and_wrapper() {
        let json = r#"{ "song": {
            "song": "Test", "bpm": 120, "speed": 2.5, "needsVoices": true,
            "player1": "bf", "player2": "dad", "gfVersion": "gf",
            "format": "psych_v1",
            "events": [[1000, [["Hey!", "0", 1], ["Camera Flash", "", ""]]]],
            "notes": [
              { "mustHitSection": true, "sectionBeats": 4,
                "sectionNotes": [[0, 2, 0], [500, 5, 250, "Hurt Note"], [900, 1, 0, 2]] },
              { "mustHitSection": false, "changeBPM": true, "bpm": 140, "sectionNotes": [] }
            ] } }"#;
        let song = Song::parse(json).unwrap();
        assert_eq!(song.song, "Test");
        assert_eq!(song.format, "psych_v1");
        assert_eq!(song.notes.len(), 2);
        assert_eq!(song.notes[0].notes[0], ChartNote { time: 0.0, data: 2, length: 0.0, note_type: String::new() });
        assert_eq!(song.notes[0].notes[1].note_type, "Hurt Note");
        assert_eq!(song.notes[0].notes[1].length, 250.0);
        // numeric note type maps through DEFAULT_NOTE_TYPES
        assert_eq!(song.notes[0].notes[2].note_type, "Hey!");
        // missing sectionBeats defaults to 4
        assert_eq!(song.notes[1].section_beats, 4.0);
        assert!(song.notes[1].change_bpm && song.notes[1].bpm == Some(140.0));
        assert_eq!(song.events.len(), 1);
        assert_eq!(song.events[0].events[0].value2, "1");
    }

    #[test]
    fn converts_legacy_chart() {
        // Legacy: columns are relative to mustHitSection; negative column = event;
        // player3 is the girlfriend; numeric note types.
        let json = r#"{ "song": { "song": "Old", "bpm": 100, "speed": 1, "needsVoices": false,
            "player1": "bf", "player2": "dad", "player3": "gf",
            "notes": [
              { "mustHitSection": true, "lengthInSteps": 16,
                "sectionNotes": [[0, 0, 0], [100, 5, 0], [200, -1, "Hey!", "1", "x"]] },
              { "mustHitSection": false, "lengthInSteps": 16,
                "sectionNotes": [[1000, 0, 0], [1100, 4, 0]] }
            ] } }"#;
        let song = Song::parse(json).unwrap();
        assert_eq!(song.format, "psych_v1_convert");
        assert_eq!(song.gf_version, "gf");
        // mustHit section: data 0 -> player(0); data 5 -> opponent(4 + 1)
        assert_eq!(song.notes[0].notes.len(), 2);
        assert_eq!(song.notes[0].notes[0].data, 0);
        assert_eq!(song.notes[0].notes[1].data, 5);
        // non-mustHit section: data 0 -> opponent(4), data 4 -> player(0)
        assert_eq!(song.notes[1].notes[0].data, 4);
        assert_eq!(song.notes[1].notes[1].data, 0);
        // event extracted out of the notes
        assert_eq!(song.events.len(), 1);
        assert_eq!(song.events[0].time, 200.0);
        assert_eq!(song.events[0].events[0].name, "Hey!");
        assert_eq!(song.notes[0].section_beats, 4.0);
    }

    #[test]
    fn rejects_garbage() {
        assert!(Song::parse("not json").is_err());
        assert!(Song::parse("[1,2,3]").is_err());
    }

    #[test]
    fn vanilla_stages() {
        assert_eq!(vanilla_song_stage("south"), "spooky");
        assert_eq!(vanilla_song_stage("bopeebo"), "stage");
        assert_eq!(vanilla_song_stage("stress"), "tank");
    }
}
