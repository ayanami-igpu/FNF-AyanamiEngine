//! Window, renderer, audio and touch input for the Rust port of FNF-AyanamiEngine.

mod layout;
pub mod assets;
pub mod audio;
pub mod font;
pub mod game;
pub mod gfx;
pub mod input;
pub mod menu;
pub mod play;
pub mod results;
pub mod scene;
pub mod sprites;

pub mod window;
pub mod headless;

#[cfg(target_os = "android")]
mod android;

#[cfg(target_os = "ios")]
pub mod ios;
