//! Loading and drawing of animated sprites: texture cache, characters, camera.

use std::collections::HashMap;
use std::rc::Rc;

use ayanami_core::animation::{Animation, Animator};
use ayanami_core::character::{CharacterFile, CharacterState};
use ayanami_core::conductor::Conductor;
use ayanami_core::sparrow::Atlas;

use crate::assets::Assets;
use crate::gfx::{FrameDraw, Gfx, Sheet, VIRTUAL_H, VIRTUAL_W};

/// Cache of loaded images, keyed by the resolved asset path.
#[derive(Default)]
pub struct Resources {
    cache: HashMap<String, Option<Rc<Sheet>>>,
}

impl Resources {
    pub fn new() -> Resources {
        Resources::default()
    }

    /// Loads `images/<key>.png` together with its `images/<key>.xml` atlas. A
    /// missing atlas makes the whole image a single frame.
    pub fn sheet(&mut self, gfx: &mut Gfx, assets: &Assets, key: &str) -> Option<Rc<Sheet>> {
        self.load(gfx, assets, key, true)
    }

    /// Loads `images/<key>.png` as a single frame.
    pub fn image(&mut self, gfx: &mut Gfx, assets: &Assets, key: &str) -> Option<Rc<Sheet>> {
        self.load(gfx, assets, key, false)
    }

    fn load(&mut self, gfx: &mut Gfx, assets: &Assets, key: &str, with_atlas: bool) -> Option<Rc<Sheet>> {
        let png = format!("images/{key}.png");
        let resolved = assets.resolve(&png)?;
        let cache_key = format!("{resolved}|{with_atlas}");
        if let Some(hit) = self.cache.get(&cache_key) {
            return hit.clone();
        }
        let sheet = (|| {
            let bytes = assets.read(&png)?;
            let (tex, size) = match gfx.create_texture_from_png(&bytes) {
                Ok(t) => t,
                Err(e) => {
                    log::warn!("{png}: {e}");
                    return None;
                }
            };
            let atlas = if with_atlas {
                assets
                    .read_string(&format!("images/{key}.xml"))
                    .and_then(|xml| match Atlas::parse(&xml) {
                        Ok(a) => Some(a),
                        Err(e) => {
                            log::warn!("images/{key}.xml: {e}");
                            None
                        }
                    })
            } else {
                None
            };
            Some(Rc::new(match atlas {
                Some(a) => Sheet::new(tex, a, size),
                None => Sheet::whole(tex, size),
            }))
        })();
        if sheet.is_none() {
            log::warn!("could not load image '{key}'");
        }
        self.cache.insert(cache_key, sheet.clone());
        sheet
    }
}

/// A 2D camera: scroll and zoom around the centre of the virtual screen.
#[derive(Debug, Clone, Copy)]
pub struct Cam {
    pub scroll_x: f32,
    pub scroll_y: f32,
    pub zoom: f32,
}

impl Cam {
    /// A camera that does not move (used for the HUD).
    pub fn fixed() -> Cam {
        Cam { scroll_x: 0.0, scroll_y: 0.0, zoom: 1.0 }
    }

    /// Looks at a world point.
    pub fn looking_at(x: f32, y: f32, zoom: f32) -> Cam {
        Cam { scroll_x: x - VIRTUAL_W / 2.0, scroll_y: y - VIRTUAL_H / 2.0, zoom }
    }

    /// World point -> screen point for an object with the given scroll factor.
    pub fn map(&self, x: f32, y: f32, scroll_factor: f32) -> (f32, f32) {
        let (cx, cy) = (VIRTUAL_W / 2.0, VIRTUAL_H / 2.0);
        (
            (x - self.scroll_x * scroll_factor - cx) * self.zoom + cx,
            (y - self.scroll_y * scroll_factor - cy) * self.zoom + cy,
        )
    }

    /// A [`FrameDraw`] for an object whose untrimmed box has its top-left at world `(x, y)`.
    pub fn frame(&self, x: f32, y: f32, scroll_factor: f32, scale: f32) -> FrameDraw {
        let (sx, sy) = self.map(x, y, scroll_factor);
        let mut d = FrameDraw::at(sx, sy);
        d.scale_x = scale * self.zoom;
        d.scale_y = scale * self.zoom;
        d
    }
}

/// An animated character (player, opponent or girlfriend).
pub struct CharSprite {
    pub file: CharacterFile,
    pub state: CharacterState,
    pub is_gf: bool,
    sheet: Rc<Sheet>,
    animator: Animator,
    offsets: HashMap<String, (f32, f32)>,
    /// Top-left of the untrimmed sprite box in world coordinates.
    pub x: f32,
    pub y: f32,
    pub flip_x: bool,
    box_size: (f32, f32),
}

impl CharSprite {
    /// Loads `characters/<name>.json` and its sprite sheet. Falls back to `bf`
    /// when the character does not exist.
    pub fn load(
        gfx: &mut Gfx,
        res: &mut Resources,
        assets: &Assets,
        name: &str,
        is_player: bool,
        is_gf: bool,
    ) -> Option<CharSprite> {
        let json = assets
            .read_string(&format!("characters/{name}.json"))
            .or_else(|| {
                log::warn!("character '{name}' not found, using bf");
                assets.read_string("characters/bf.json")
            })?;
        let file = CharacterFile::parse(&json).map_err(|e| log::warn!("character '{name}': {e}")).ok()?;
        let image_key = file.image.split(',').next().unwrap_or(&file.image).trim().to_string();
        let sheet = res.sheet(gfx, assets, &image_key)?;

        let mut animator = Animator::new();
        let mut offsets = HashMap::new();
        for a in &file.animations {
            let frames = if a.indices.is_empty() {
                sheet.atlas.frames_by_prefix(&a.name)
            } else {
                sheet.atlas.frames_by_indices(&a.name, &a.indices)
            };
            if frames.is_empty() {
                continue;
            }
            animator.add(&a.anim, Animation { frames, fps: a.fps, looped: a.looped });
            offsets.insert(a.anim.clone(), (a.offsets.first().copied().unwrap_or(0.0), a.offsets.get(1).copied().unwrap_or(0.0)));
        }

        let state = CharacterState::new(&file, is_player);
        // Only animations that really have frames may be played.
        let first_frame = ["idle", "danceLeft"]
            .iter()
            .find_map(|n| file.animations.iter().find(|a| a.anim == *n))
            .and_then(|a| sheet.atlas.frames_by_prefix(&a.name).first().copied())
            .unwrap_or(0);
        let (fw, fh) = sheet.frame_size(first_frame);
        let box_size = (fw * file.scale, fh * file.scale);
        let flip_x = file.flip_x != is_player;

        let mut c = CharSprite { file, state, is_gf, sheet, animator, offsets, x: 0.0, y: 0.0, flip_x, box_size };
        c.dance();
        Some(c)
    }

    /// Sets the stage position plus the character's own position offset.
    pub fn place(&mut self, stage_xy: [f32; 2]) {
        let (px, py) = self.file.position_xy();
        self.x = stage_xy[0] + px;
        self.y = stage_xy[1] + py;
    }

    /// Centre of the sprite box in world coordinates.
    pub fn midpoint(&self) -> (f32, f32) {
        (self.x + self.box_size.0 / 2.0, self.y + self.box_size.1 / 2.0)
    }

    pub fn play(&mut self, name: &str) {
        if let Some(anim) = self.state.play_anim(name, self.is_gf) {
            self.animator.play(&anim, true);
        }
    }

    pub fn dance(&mut self) {
        if let Some(anim) = self.state.dance(self.is_gf) {
            self.animator.play(&anim, true);
        }
    }

    pub fn bop(&mut self, beat: i32, speed_multiplier: i32) {
        if let Some(anim) = self.state.bop(beat, speed_multiplier, self.is_gf) {
            self.animator.play(&anim, true);
        }
    }

    pub fn player_dance(&mut self, conductor: &Conductor, rate: f32) {
        if let Some(anim) = self.state.player_dance(conductor, rate, self.is_gf) {
            self.animator.play(&anim, true);
        }
    }

    pub fn update(&mut self, dt: f32, rate: f32, conductor: &Conductor) {
        self.animator.update(dt, rate);
        let finished = self.animator.finished();
        if let Some(anim) = self.state.update(dt, rate, finished, conductor, self.is_gf) {
            self.animator.play(&anim, true);
        }
    }

    pub fn draw(&self, gfx: &mut Gfx, cam: &Cam, scroll_factor: f32) {
        let Some(frame) = self.animator.current_frame() else { return };
        let (ox, oy) = self.animator.current_name().and_then(|n| self.offsets.get(n)).copied().unwrap_or((0.0, 0.0));
        let mut d = cam.frame(self.x - ox, self.y - oy, scroll_factor, self.file.scale);
        d.flip_x = self.flip_x;
        self.sheet.draw(gfx, frame, &d);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn camera_centres_on_its_target() {
        let cam = Cam::looking_at(1000.0, 500.0, 1.0);
        let (x, y) = cam.map(1000.0, 500.0, 1.0);
        assert!((x - VIRTUAL_W / 2.0).abs() < 1e-3 && (y - VIRTUAL_H / 2.0).abs() < 1e-3);
    }

    #[test]
    fn zoom_scales_around_the_screen_centre() {
        let cam = Cam { scroll_x: 0.0, scroll_y: 0.0, zoom: 2.0 };
        let (x, y) = cam.map(VIRTUAL_W / 2.0 + 100.0, VIRTUAL_H / 2.0 - 50.0, 1.0);
        assert!((x - (VIRTUAL_W / 2.0 + 200.0)).abs() < 1e-3);
        assert!((y - (VIRTUAL_H / 2.0 - 100.0)).abs() < 1e-3);
    }

    #[test]
    fn scroll_factor_gives_parallax() {
        let cam = Cam::looking_at(940.0, 360.0, 1.0); // scroll_x = 300
        let near = cam.map(0.0, 0.0, 1.0).0;
        let far = cam.map(0.0, 0.0, 0.5).0;
        assert_eq!(near, -300.0);
        assert_eq!(far, -150.0);
        // Scroll factor 0 sticks to the screen.
        assert_eq!(cam.map(10.0, 0.0, 0.0).0, 10.0);
    }

    #[test]
    fn fixed_camera_is_identity() {
        assert_eq!(Cam::fixed().map(12.0, 34.0, 1.0), (12.0, 34.0));
    }
}
