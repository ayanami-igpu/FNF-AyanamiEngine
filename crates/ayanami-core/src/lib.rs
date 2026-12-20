//! Platform-independent gameplay logic for the Rust port of FNF-AyanamiEngine.
//!
//! This crate contains everything that decides *what happens* during a song and
//! nothing that decides *how it is drawn or heard*: chart parsing, the
//! [`conductor::Conductor`] timing model, hit windows and ratings, sustain
//! handling, health and score. Rendering, audio and input live in the
//! `ayanami-app` crate, which feeds this crate the song clock and key states and
//! drains [`gameplay::GameEvent`]s to play animations and sounds.
//!
//! The behaviour intentionally follows the original Haxe implementation
//! (`PlayState`, `Note`, `Conductor`, `Song`, ...) so that charts play the same.

pub mod animation;
pub mod character;
pub mod chart;
pub mod conductor;
pub mod gameplay;
pub mod paths;
pub mod rating;
pub mod settings;
pub mod sparrow;
pub mod stage;
pub mod week;

pub use chart::{Section, Song};
pub use conductor::Conductor;
pub use gameplay::{GameEvent, Lane, PlayField};
pub use rating::Rating;
pub use settings::Settings;
