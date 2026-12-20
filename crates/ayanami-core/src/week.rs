//! Week definition files (`weeks/*.json`). Port of `backend/WeekData.hx`.
//!
//! A week groups songs for the story menu and defines their freeplay entries.

use serde::Deserialize;

/// A song entry of a week: `["Bopeebo", "dad", [146, 113, 253]]`.
#[derive(Debug, Clone, PartialEq)]
pub struct WeekSong {
    pub name: String,
    /// Health icon key of the opponent.
    pub icon: String,
    /// Freeplay background colour.
    pub color: [u8; 3],
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
struct RawWeek {
    #[serde(default)]
    songs: Vec<serde_json::Value>,
    #[serde(default, rename = "weekCharacters")]
    week_characters: Vec<String>,
    #[serde(default, rename = "weekBackground")]
    week_background: String,
    #[serde(default, rename = "storyName")]
    story_name: String,
    #[serde(default, rename = "weekBefore")]
    week_before: String,
    #[serde(default, rename = "weekName")]
    week_name: String,
    #[serde(default, rename = "startUnlocked")]
    start_unlocked: bool,
    #[serde(default, rename = "hideStoryMode")]
    hide_story_mode: bool,
    #[serde(default, rename = "hideFreeplay")]
    hide_freeplay: bool,
}

/// A parsed week.
#[derive(Debug, Clone, PartialEq)]
pub struct Week {
    pub songs: Vec<WeekSong>,
    pub week_characters: Vec<String>,
    pub week_background: String,
    pub story_name: String,
    pub week_before: String,
    pub week_name: String,
    pub start_unlocked: bool,
    pub hide_story_mode: bool,
    pub hide_freeplay: bool,
}

impl Week {
    pub fn parse(json: &str) -> Result<Week, serde_json::Error> {
        let raw: RawWeek = serde_json::from_str(json)?;
        let songs = raw
            .songs
            .iter()
            .filter_map(|entry| {
                let arr = entry.as_array()?;
                let name = arr.first()?.as_str()?.to_string();
                let icon = arr.get(1).and_then(|v| v.as_str()).unwrap_or("face").to_string();
                let color = arr
                    .get(2)
                    .and_then(|v| v.as_array())
                    .filter(|c| c.len() >= 3)
                    .map(|c| {
                        let ch = |i: usize| c[i].as_u64().unwrap_or(146).min(255) as u8;
                        [ch(0), ch(1), ch(2)]
                    })
                    .unwrap_or([146, 113, 253]);
                Some(WeekSong { name, icon, color })
            })
            .collect();
        Ok(Week {
            songs,
            week_characters: raw.week_characters,
            week_background: raw.week_background,
            story_name: raw.story_name,
            week_before: raw.week_before,
            week_name: raw.week_name,
            start_unlocked: raw.start_unlocked,
            hide_story_mode: raw.hide_story_mode,
            hide_freeplay: raw.hide_freeplay,
        })
    }
}

/// Parses a `weekList.txt`: one week file name per line.
pub fn parse_week_list(text: &str) -> Vec<String> {
    text.lines().map(str::trim).filter(|l| !l.is_empty()).map(str::to_string).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_week() {
        let w = Week::parse(
            r#"{ "songs": [["Bopeebo","dad",[146,113,253]],["Fresh","dad",[1,2,3]]],
                 "weekCharacters": ["dad","bf","gf"], "weekBackground": "stage",
                 "storyName": "Daddy Dearest", "weekBefore": "tutorial", "weekName": "Week 1",
                 "startUnlocked": true, "hideStoryMode": false, "hideFreeplay": false }"#,
        )
        .unwrap();
        assert_eq!(w.songs.len(), 2);
        assert_eq!(w.songs[0].name, "Bopeebo");
        assert_eq!(w.songs[1].color, [1, 2, 3]);
        assert_eq!(w.week_name, "Week 1");
        assert!(w.start_unlocked);
    }

    #[test]
    fn week_list() {
        assert_eq!(parse_week_list("tutorial\nweek1\r\n\n week2 \n"), vec!["tutorial", "week1", "week2"]);
    }
}
