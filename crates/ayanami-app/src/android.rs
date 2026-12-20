//! Android entry point (NativeActivity). Not compiled on other platforms.
//!
//! The Java side is a plain `android.app.NativeActivity` that loads
//! `libayanami_app.so`; `android_main` below is what `android-activity` calls.
//! Game assets are read straight from the APK through the `AssetManager`.

use std::sync::Arc;

use android_activity::AndroidApp;
use winit::event_loop::EventLoop;
use winit::platform::android::EventLoopBuilderExtAndroid;

use crate::assets::AndroidRaw;

#[no_mangle]
fn android_main(app: AndroidApp) {
    android_logger::init_once(
        android_logger::Config::default().with_max_level(log::LevelFilter::Info).with_tag("ayanami"),
    );
    let raw = Arc::new(AndroidRaw::new(app.asset_manager()));
    // Private per-app storage: no permission needed.
    let settings_path = app.internal_data_path().map(|dir| dir.join("settings.json"));

    let event_loop = match EventLoop::builder().with_android_app(app).build() {
        Ok(l) => l,
        Err(e) => {
            log::error!("could not create the event loop: {e}");
            return;
        }
    };
    if let Err(e) = crate::window::run(event_loop, raw, settings_path) {
        log::error!("{e}");
    }
}
