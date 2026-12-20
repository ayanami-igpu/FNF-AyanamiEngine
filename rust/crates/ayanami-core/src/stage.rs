//! Stage definition files (`stages/*.json`). Port of `backend/StageData.hx`.

use serde::Deserialize;

fn default_zoom() -> f32 {
    1.0
}

fn default_camera_speed() -> f32 {
    1.0
}

fn default_bf() -> [f32; 2] {
    [770.0, 100.0]
}

fn default_gf() -> [f32; 2] {
    [400.0, 130.0]
}

fn default_dad() -> [f32; 2] {
    [100.0, 100.0]
}

/// A stage file. Missing fields use the defaults of the original engine.
#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct StageFile {
    #[serde(default)]
    pub directory: String,
    #[serde(default = "default_zoom", rename = "defaultZoom")]
    pub default_zoom: f32,
    #[serde(default, rename = "stageUI")]
    pub stage_ui: String,
    #[serde(default = "default_bf")]
    pub boyfriend: [f32; 2],
    #[serde(default = "default_gf")]
    pub girlfriend: [f32; 2],
    #[serde(default = "default_dad")]
    pub opponent: [f32; 2],
    #[serde(default)]
    pub hide_girlfriend: bool,
    #[serde(default)]
    pub camera_boyfriend: [f32; 2],
    #[serde(default)]
    pub camera_opponent: [f32; 2],
    #[serde(default)]
    pub camera_girlfriend: [f32; 2],
    #[serde(default = "default_camera_speed")]
    pub camera_speed: f32,
}

impl Default for StageFile {
    fn default() -> Self {
        Self {
            directory: String::new(),
            default_zoom: default_zoom(),
            stage_ui: String::new(),
            boyfriend: default_bf(),
            girlfriend: default_gf(),
            opponent: default_dad(),
            hide_girlfriend: false,
            camera_boyfriend: [0.0; 2],
            camera_opponent: [0.0; 2],
            camera_girlfriend: [0.0; 2],
            camera_speed: default_camera_speed(),
        }
    }
}

impl StageFile {
    pub fn parse(json: &str) -> Result<StageFile, serde_json::Error> {
        serde_json::from_str(json)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_base_stage() {
        let f = StageFile::parse(
            r#"{ "directory": "week1", "defaultZoom": 0.9, "stageUI": "",
                 "boyfriend": [770, 100], "girlfriend": [400, 130], "opponent": [100, 100],
                 "hide_girlfriend": false, "camera_speed": 1,
                 "preload": { "images/stageback": 3 } }"#,
        )
        .unwrap();
        assert_eq!(f.directory, "week1");
        assert!((f.default_zoom - 0.9).abs() < 1e-6);
        assert_eq!(f.boyfriend, [770.0, 100.0]);
    }

    #[test]
    fn missing_fields_fall_back() {
        let f = StageFile::parse("{}").unwrap();
        assert_eq!(f, StageFile::default());
    }
}
