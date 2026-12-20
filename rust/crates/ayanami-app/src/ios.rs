//! iOS entry point. Not compiled on other platforms.
//!
//! The Xcode project links this crate as a static library and calls
//! [`ayanami_ios_main`] from `main()` (see `ios/README.md`). The function never
//! returns while the app is running.

use std::ffi::{c_char, CStr};
use std::path::PathBuf;
use std::sync::Arc;

use winit::event_loop::EventLoop;

use crate::assets::FsRaw;

/// Starts the game.
///
/// `assets_dir` is the `assets` folder inside the app bundle and `data_dir`
/// a writable folder (the Documents directory) for the settings file. Both are
/// NUL-terminated UTF-8 strings.
///
/// # Safety
/// Both pointers must be valid, NUL-terminated C strings.
#[no_mangle]
pub unsafe extern "C" fn ayanami_ios_main(assets_dir: *const c_char, data_dir: *const c_char) {
    if assets_dir.is_null() || data_dir.is_null() {
        eprintln!("ayanami: assets_dir and data_dir must not be null");
        return;
    }
    // SAFETY: the caller guarantees valid C strings.
    let (assets, data) = unsafe {
        (
            CStr::from_ptr(assets_dir).to_string_lossy().into_owned(),
            CStr::from_ptr(data_dir).to_string_lossy().into_owned(),
        )
    };
    let event_loop = match EventLoop::new() {
        Ok(l) => l,
        Err(e) => {
            eprintln!("ayanami: could not create the event loop: {e}");
            return;
        }
    };
    let raw = Arc::new(FsRaw::new(assets));
    if let Err(e) = crate::window::run(event_loop, raw, Some(PathBuf::from(data).join("settings.json"))) {
        eprintln!("ayanami: {e}");
    }
}
