//! HUD layout loaded from `config/layout.json` in the asset folder.
//! Coordinates use the virtual 1280x720 space. Missing keys keep their defaults.

use crate::assets::Assets;

macro_rules! layout {
    ($($name:ident = $value:expr),* $(,)?) => {
        #[derive(Clone, Debug)]
        pub struct Layout { $(pub $name: f32),* }

        impl Default for Layout {
            fn default() -> Self { Self { $($name: $value),* } }
        }

        impl Layout {
            /// Reads the config file. An invalid file is logged and ignored.
            pub fn load(assets: &Assets) -> Self {
                let mut layout = Self::default();
                let Some(text) = assets.read_string("config/layout.json") else { return layout };
                match serde_json::from_str::<serde_json::Value>(&text) {
                    Ok(json) => {
                        $(if let Some(v) = json.get(stringify!($name)).and_then(|v| v.as_f64()) {
                            layout.$name = v as f32;
                        })*
                    }
                    Err(e) => log::warn!("config/layout.json: {e}"),
                }
                layout
            }
        }
    };
}

layout!(
    strum_x = 42.0,
    strum_x_middle = -278.0,
    strum_y_up = 50.0,
    strum_y_down = 570.0,
    note_spacing = 112.0,
    opponent_offset_x = 0.0,
    opponent_offset_y = 0.0,
    player_offset_x = 0.0,
    player_offset_y = 0.0,
    health_bar_offset_x = 0.0,
    health_bar_y_up = 640.8,
    health_bar_y_down = 79.2,
    icon_scale = 1.0,
    score_offset_y = 40.0,
    score_size = 20.0,
    title_x = 640.0,
    title_y = 14.0,
    title_size = 26.0,
    touch_label_y = 660.0,
    touch_label_size = 26.0,
);
