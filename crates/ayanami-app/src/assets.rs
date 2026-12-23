//! Asset access.
//!
//! The original engine looks an asset up in several folders in order
//! (`Paths.getPath`): the shared folder, the base game folder, the folder of the
//! current week and finally the asset root. [`Assets`] reproduces that lookup on
//! top of a [`RawAssets`] backend, so the game code is identical on every
//! platform:
//!
//! * desktop and iOS read from a folder on disk ([`FsRaw`]),
//! * Android reads from the APK through the `AssetManager` (`AndroidRaw`).

use std::path::PathBuf;
use std::sync::Arc;

/// A source of raw asset bytes addressed by a relative, `/` separated path.
pub trait RawAssets: Send + Sync {
    fn read(&self, path: &str) -> Option<Vec<u8>>;
    fn exists(&self, path: &str) -> bool;
}

/// Assets in a folder of the file system.
pub struct FsRaw {
    base: PathBuf,
}

impl FsRaw {
    pub fn new(base: impl Into<PathBuf>) -> Self {
        Self { base: base.into() }
    }

    pub fn base(&self) -> &std::path::Path {
        &self.base
    }
}

impl RawAssets for FsRaw {
    fn read(&self, path: &str) -> Option<Vec<u8>> {
        std::fs::read(self.base.join(path)).ok()
    }

    fn exists(&self, path: &str) -> bool {
        self.base.join(path).is_file()
    }
}

/// Assets inside the Android APK.
#[cfg(target_os = "android")]
pub struct AndroidRaw {
    manager: ndk::asset::AssetManager,
}

#[cfg(target_os = "android")]
impl AndroidRaw {
    pub fn new(manager: ndk::asset::AssetManager) -> Self {
        Self { manager }
    }
}

#[cfg(target_os = "android")]
impl RawAssets for AndroidRaw {
    fn read(&self, path: &str) -> Option<Vec<u8>> {
        use std::io::Read;
        let name = std::ffi::CString::new(path).ok()?;
        let mut asset = self.manager.open(&name)?;
        let mut bytes = Vec::new();
        asset.read_to_end(&mut bytes).ok()?;
        Some(bytes)
    }

    fn exists(&self, path: &str) -> bool {
        std::ffi::CString::new(path).ok().map_or(false, |name| self.manager.open(&name).is_some())
    }
}

/// Looks in `top` first (user imported files), then in `bottom` (the APK).
pub struct OverlayRaw {
    pub top: Arc<dyn RawAssets>,
    pub bottom: Arc<dyn RawAssets>,
}

impl RawAssets for OverlayRaw {
    fn read(&self, path: &str) -> Option<Vec<u8>> {
        self.top.read(path).or_else(|| self.bottom.read(path))
    }

    fn exists(&self, path: &str) -> bool {
        self.top.exists(path) || self.bottom.exists(path)
    }
}

/// Layered asset lookup. Cheap to clone.
#[derive(Clone)]
pub struct Assets {
    raw: Arc<dyn RawAssets>,
    /// Folder of the current week (e.g. `week1`), searched after the shared folders.
    level: Option<String>,
}

impl Assets {
    pub fn new(raw: Arc<dyn RawAssets>) -> Self {
        Self { raw, level: None }
    }

    /// A copy that also searches `base_game/<level>`.
    pub fn with_level(&self, level: Option<&str>) -> Assets {
        Assets { raw: self.raw.clone(), level: level.filter(|l| !l.is_empty()).map(str::to_string) }
    }

    /// Every location `path` is looked up in, in priority order.
    pub fn candidates(&self, path: &str) -> Vec<String> {
        let path = path.trim_start_matches('/');
        let mut list = vec![format!("shared/{path}"), format!("base_game/shared/{path}")];
        if let Some(level) = &self.level {
            list.push(format!("base_game/{level}/{path}"));
        }
        list.push(format!("base_game/{path}"));
        list.push(path.to_string());
        list
    }

    /// The first location where `path` exists.
    pub fn resolve(&self, path: &str) -> Option<String> {
        self.candidates(path).into_iter().find(|p| self.raw.exists(p))
    }

    pub fn exists(&self, path: &str) -> bool {
        self.resolve(path).is_some()
    }

    pub fn read(&self, path: &str) -> Option<Vec<u8>> {
        self.candidates(path).into_iter().find_map(|p| self.raw.read(&p))
    }

    pub fn read_string(&self, path: &str) -> Option<String> {
        self.read(path).and_then(|b| String::from_utf8(b).ok())
    }

    /// Reads an audio file given without extension (`ogg`, then `mp3`, then `wav`).
    pub fn read_audio(&self, stem: &str) -> Option<Vec<u8>> {
        ["ogg", "mp3", "wav"].iter().find_map(|ext| self.read(&format!("{stem}.{ext}")))
    }
}

/// Finds the asset folder on desktop platforms.
///
/// Order: the `AYANAMI_ASSETS` environment variable, `./assets`, `assets` next
/// to the executable.
pub fn find_desktop_assets() -> Result<PathBuf, String> {
    let mut tried = Vec::new();
    if let Ok(dir) = std::env::var("AYANAMI_ASSETS") {
        tried.push(PathBuf::from(dir));
    }
    tried.push(PathBuf::from("assets"));
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            tried.push(parent.join("assets"));
        }
    }
    for dir in &tried {
        if dir.join("shared").is_dir() || dir.join("base_game").is_dir() {
            return Ok(dir.clone());
        }
    }
    Err(format!(
        "could not find the game assets. Set AYANAMI_ASSETS to the `assets` folder of FNF-AyanamiEngine. Looked in: {}",
        tried.iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join(", ")
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    struct Mem(HashMap<String, Vec<u8>>);
    impl RawAssets for Mem {
        fn read(&self, path: &str) -> Option<Vec<u8>> {
            self.0.get(path).cloned()
        }
        fn exists(&self, path: &str) -> bool {
            self.0.contains_key(path)
        }
    }

    fn assets(files: &[&str]) -> Assets {
        Assets::new(Arc::new(Mem(files.iter().map(|f| (f.to_string(), f.as_bytes().to_vec())).collect())))
    }

    #[test]
    fn shared_wins_over_base_game() {
        let a = assets(&["shared/images/a.png", "base_game/shared/images/a.png"]);
        assert_eq!(a.resolve("images/a.png").unwrap(), "shared/images/a.png");
    }

    #[test]
    fn level_folder_is_searched_only_when_set() {
        let a = assets(&["base_game/week1/images/stageback.png"]);
        assert!(a.resolve("images/stageback.png").is_none());
        let a = a.with_level(Some("week1"));
        assert_eq!(a.resolve("images/stageback.png").unwrap(), "base_game/week1/images/stageback.png");
    }

    #[test]
    fn songs_and_audio_extensions() {
        let a = assets(&["base_game/songs/bopeebo/Inst.ogg", "shared/sounds/x.mp3"]);
        assert!(a.read_audio("songs/bopeebo/Inst").is_some());
        assert!(a.read_audio("sounds/x").is_some());
        assert!(a.read_audio("sounds/missing").is_none());
    }
}
