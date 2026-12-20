//! Off-screen rendering: plays a song for a fixed number of simulated seconds
//! and writes a PNG. Used to check the renderer on machines without a display
//! (a software Vulkan driver such as lavapipe is enough).

use std::path::PathBuf;
use std::sync::Arc;

use crate::assets::{Assets, RawAssets};
use crate::game::Game;

pub struct ScreenshotArgs {
    pub output: PathBuf,
    /// Song to play; `None` renders the menu.
    pub song: Option<String>,
    pub difficulty: String,
    /// Simulated seconds since the start of the song.
    pub at: f32,
    pub botplay: bool,
    pub width: u32,
    pub height: u32,
}

impl ScreenshotArgs {
    pub fn parse(args: &[String]) -> Result<ScreenshotArgs, String> {
        let mut out = ScreenshotArgs {
            output: PathBuf::new(),
            song: None,
            difficulty: "Normal".into(),
            at: 0.0,
            botplay: false,
            width: 1280,
            height: 720,
        };
        let mut it = args.iter();
        while let Some(arg) = it.next() {
            let mut value = |name: &str| it.next().cloned().ok_or(format!("{name} needs a value"));
            match arg.as_str() {
                "--screenshot" => out.output = PathBuf::from(value("--screenshot")?),
                "--song" => out.song = Some(value("--song")?),
                "--difficulty" => out.difficulty = value("--difficulty")?,
                "--at" => out.at = value("--at")?.parse().map_err(|_| "--at must be a number of seconds".to_string())?,
                "--width" => out.width = value("--width")?.parse().map_err(|_| "--width must be a number")?,
                "--height" => out.height = value("--height")?.parse().map_err(|_| "--height must be a number")?,
                "--botplay" => out.botplay = true,
                other => return Err(format!("unknown argument '{other}'")),
            }
        }
        if out.output.as_os_str().is_empty() {
            return Err("--screenshot needs an output path".into());
        }
        Ok(out)
    }
}

/// Renders one frame to `args.output`.
pub fn run(raw: Arc<dyn RawAssets>, args: &ScreenshotArgs) -> Result<(), String> {
    let gfx = pollster::block_on(crate::gfx::Gfx::new_headless())?;
    let mut game = Game::new(gfx, Assets::new(raw), Default::default(), None, false)?;
    game.resize(args.width, args.height);
    game.set_botplay(args.botplay);
    if let Some(song) = &args.song {
        game.start_song(song, &args.difficulty);
    }
    const STEP: f32 = 1.0 / 60.0;
    // Song time starts after the countdown (five beats), which `frame` simulates too.
    let frames = (args.at / STEP).ceil() as usize;
    for _ in 0..frames {
        game.frame(STEP);
        if game.quit {
            break;
        }
    }
    game.frame(STEP);
    let pixels = game.gfx.render_to_pixels(args.width, args.height);
    image::save_buffer(&args.output, &pixels, args.width, args.height, image::ColorType::Rgba8)
        .map_err(|e| format!("could not write {}: {e}", args.output.display()))
}
