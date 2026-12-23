//! Android entry point (NativeActivity). Not compiled on other platforms.
//!
//! The Java side is a plain `android.app.NativeActivity` that loads
//! `libayanami_app.so`; `android_main` below is what `android-activity` calls.
//! Assets are read from `/storage/emulated/0/Ayanami` first, then from the APK.

use std::sync::Arc;
use std::time::Duration;

use android_activity::{AndroidApp, MainEvent, PollEvent};
use jni::objects::{JObject, JValue};
use jni::JavaVM;
use winit::event_loop::EventLoop;
use winit::platform::android::EventLoopBuilderExtAndroid;

use crate::assets::{AndroidRaw, FsRaw, OverlayRaw};

const EXTERNAL_DIR: &str = "/storage/emulated/0/Ayanami";

#[no_mangle]
fn android_main(app: AndroidApp) {
    android_logger::init_once(
        android_logger::Config::default().with_max_level(log::LevelFilter::Info).with_tag("ayanami"),
    );
    match ensure_storage_access(&app) {
        Ok(true) => {}
        Ok(false) => {
            // Wait for the user to grant access, then exit so the next launch starts clean.
            let mut destroyed = false;
            while !destroyed && !matches!(ensure_access_state(&app), Ok(true)) {
                app.poll_events(Some(Duration::from_millis(500)), |event| {
                    destroyed |= matches!(event, PollEvent::Main(MainEvent::Destroy));
                });
            }
            std::process::exit(0);
        }
        Err(e) => log::error!("storage permission: {e}"),
    }
    if let Err(e) = std::fs::create_dir_all(format!("{EXTERNAL_DIR}/config")) {
        log::warn!("could not create {EXTERNAL_DIR}: {e}");
    }
    let raw = Arc::new(OverlayRaw {
        top: Arc::new(FsRaw::new(EXTERNAL_DIR)),
        bottom: Arc::new(AndroidRaw::new(app.asset_manager())),
    });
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

fn ensure_access_state(app: &AndroidApp) -> jni::errors::Result<bool> {
    storage_access(app, false)
}

/// Returns `true` if the app can read shared storage, otherwise asks for access.
fn ensure_storage_access(app: &AndroidApp) -> jni::errors::Result<bool> {
    storage_access(app, true)
}

fn storage_access(app: &AndroidApp, request: bool) -> jni::errors::Result<bool> {
    // SAFETY: both pointers are provided by the running NativeActivity.
    let vm = unsafe { JavaVM::from_raw(app.vm_as_ptr().cast()) }?;
    let activity = unsafe { JObject::from_raw(app.activity_as_ptr().cast()) };
    let mut env = vm.attach_current_thread()?;
    let sdk = env.get_static_field("android/os/Build$VERSION", "SDK_INT", "I")?.i()?;
    if sdk >= 30 {
        let granted = env
            .call_static_method("android/os/Environment", "isExternalStorageManager", "()Z", &[])?
            .z()?;
        if !granted && request {
            // Opens the "All files access" list.
            let action = env.new_string("android.settings.MANAGE_ALL_FILES_ACCESS_PERMISSION")?;
            let intent = env.new_object("android/content/Intent", "(Ljava/lang/String;)V", &[JValue::Object(&action)])?;
            env.call_method(&intent, "addFlags", "(I)Landroid/content/Intent;", &[JValue::Int(0x1000_0000)])?;
            env.call_method(&activity, "startActivity", "(Landroid/content/Intent;)V", &[JValue::Object(&intent)])?;
        }
        return Ok(granted);
    }
    let name = env.new_string("android.permission.WRITE_EXTERNAL_STORAGE")?;
    let granted = env
        .call_method(&activity, "checkSelfPermission", "(Ljava/lang/String;)I", &[JValue::Object(&name)])?
        .i()?
        == 0;
    if !granted && request {
        let list = env.new_object_array(1, "java/lang/String", &name)?;
        env.call_method(&activity, "requestPermissions", "([Ljava/lang/String;I)V", &[JValue::Object(&list), JValue::Int(1)])?;
    }
    Ok(granted)
}
