//! Desktop entry point.
//!
//! ```text
//! ayanami                                   play (assets from $AYANAMI_ASSETS or ./assets)
//! ayanami --screenshot out.png [--song bopeebo] [--difficulty Normal] [--at 12.5] [--botplay]
//! ```

#[cfg(not(any(target_os = "android", target_os = "ios")))]
use std::{path::PathBuf, sync::Arc};

#[cfg(not(any(target_os = "android", target_os = "ios")))]
use ayanami_app::{
    assets::{find_desktop_assets, FsRaw},
    headless::{self, ScreenshotArgs},
};

/// Per-user folder for the settings file.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn config_file() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("APPDATA").map(PathBuf::from))
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
    Some(base.join("ayanami-rs").join("settings.json"))
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn main() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).init();

    let assets_dir = match find_desktop_assets() {
        Ok(dir) => dir,
        Err(e) => {
            eprintln!("error: {e}");
            std::process::exit(2);
        }
    };
    let raw = Arc::new(FsRaw::new(assets_dir));

    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = if args.iter().any(|a| a == "--screenshot") {
        match ScreenshotArgs::parse(&args) {
            Ok(parsed) => headless::run(raw, &parsed),
            Err(e) => Err(e),
        }
    } else {
        let event_loop = match winit::event_loop::EventLoop::new() {
            Ok(l) => l,
            Err(e) => {
                eprintln!("error: could not create the event loop: {e}");
                std::process::exit(1);
            }
        };
        ayanami_app::window::run(event_loop, raw, config_file())
    };
    if let Err(e) = result {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}

/// On mobile the game starts from the library entry point, not from `main`.
#[cfg(any(target_os = "android", target_os = "ios"))]
fn main() {}
