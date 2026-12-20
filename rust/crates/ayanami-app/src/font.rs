//! Text rendering with a glyph atlas built from a TrueType font (`vcr.ttf`).
//!
//! The printable ASCII range is rasterized once into a single texture. Text of
//! any size is then drawn by scaling those glyphs, which is plenty for a game
//! HUD and avoids re-rasterizing on every size change.

use std::collections::HashMap;

use ab_glyph::{Font as _, FontRef, PxScale, ScaleFont};

use crate::gfx::{Gfx, Quad, TexId};

/// Pixel size the glyphs are rasterized at.
const ATLAS_PX: f32 = 64.0;
const ATLAS_W: usize = 1024;
const PADDING: usize = 2;

#[derive(Debug, Clone, Copy)]
struct Glyph {
    /// Region in the atlas in pixels.
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    /// Offset of the bitmap from the pen position (y grows down from the baseline).
    bearing_x: f32,
    bearing_y: f32,
    advance: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
}

pub struct Font {
    tex: TexId,
    atlas_w: f32,
    atlas_h: f32,
    glyphs: HashMap<char, Glyph>,
    ascent: f32,
    line_height: f32,
}

impl Font {
    /// Builds the atlas from the bytes of a `.ttf` file.
    pub fn new(gfx: &mut Gfx, ttf: &[u8]) -> Result<Font, String> {
        let font = FontRef::try_from_slice(ttf).map_err(|e| format!("invalid font: {e}"))?;
        let scaled = font.as_scaled(PxScale::from(ATLAS_PX));

        // First pass: rasterize and pack into rows.
        struct Raster {
            ch: char,
            w: usize,
            h: usize,
            coverage: Vec<u8>,
            bearing_x: f32,
            bearing_y: f32,
            advance: f32,
        }
        let mut rasters = Vec::new();
        for ch in (32u8..127).map(char::from) {
            let glyph = scaled.scaled_glyph(ch);
            let advance = scaled.h_advance(glyph.id);
            match scaled.outline_glyph(glyph) {
                Some(outlined) => {
                    let b = outlined.px_bounds();
                    let (w, h) = (b.width().ceil() as usize, b.height().ceil() as usize);
                    let mut coverage = vec![0u8; w * h];
                    outlined.draw(|x, y, c| {
                        let (x, y) = (x as usize, y as usize);
                        if x < w && y < h {
                            coverage[y * w + x] = (c.clamp(0.0, 1.0) * 255.0) as u8;
                        }
                    });
                    rasters.push(Raster { ch, w, h, coverage, bearing_x: b.min.x, bearing_y: b.min.y + scaled.ascent(), advance });
                }
                // Whitespace has no outline but still advances the pen.
                None => rasters.push(Raster { ch, w: 0, h: 0, coverage: Vec::new(), bearing_x: 0.0, bearing_y: 0.0, advance }),
            }
        }

        let (mut x, mut y, mut row_h) = (PADDING, PADDING, 0usize);
        let mut placed = Vec::new();
        for r in &rasters {
            if x + r.w + PADDING > ATLAS_W {
                x = PADDING;
                y += row_h + PADDING;
                row_h = 0;
            }
            placed.push((x, y));
            x += r.w + PADDING;
            row_h = row_h.max(r.h);
        }
        let atlas_h = (y + row_h + PADDING).next_power_of_two();

        let mut rgba = vec![0u8; ATLAS_W * atlas_h * 4];
        let mut glyphs = HashMap::new();
        for (r, &(px, py)) in rasters.iter().zip(&placed) {
            for row in 0..r.h {
                for col in 0..r.w {
                    let i = ((py + row) * ATLAS_W + px + col) * 4;
                    rgba[i..i + 3].copy_from_slice(&[255, 255, 255]);
                    rgba[i + 3] = r.coverage[row * r.w + col];
                }
            }
            glyphs.insert(
                r.ch,
                Glyph {
                    x: px as f32,
                    y: py as f32,
                    w: r.w as f32,
                    h: r.h as f32,
                    bearing_x: r.bearing_x,
                    bearing_y: r.bearing_y,
                    advance: r.advance,
                },
            );
        }

        let tex = gfx.create_texture(ATLAS_W as u32, atlas_h as u32, &rgba);
        Ok(Font {
            tex,
            atlas_w: ATLAS_W as f32,
            atlas_h: atlas_h as f32,
            glyphs,
            ascent: scaled.ascent(),
            line_height: scaled.height() + scaled.line_gap(),
        })
    }

    fn glyph(&self, ch: char) -> Option<&Glyph> {
        self.glyphs.get(&ch).or_else(|| self.glyphs.get(&'?'))
    }

    /// Width of a single line of text drawn at `size` pixels.
    pub fn measure(&self, text: &str, size: f32) -> f32 {
        let k = size / ATLAS_PX;
        text.chars().filter_map(|c| self.glyph(c)).map(|g| g.advance * k).sum()
    }

    /// Height of one line at `size` pixels.
    pub fn line_height(&self, size: f32) -> f32 {
        self.line_height * size / ATLAS_PX
    }

    /// Draws one line. `(x, y)` is the top-left corner of the line box, or the
    /// top centre / top right depending on `align`.
    pub fn draw(&self, gfx: &mut Gfx, text: &str, x: f32, y: f32, size: f32, color: [f32; 4], align: Align) {
        let k = size / ATLAS_PX;
        let width = self.measure(text, size);
        let mut pen = match align {
            Align::Left => x,
            Align::Center => x - width / 2.0,
            Align::Right => x - width,
        };
        for ch in text.chars() {
            let Some(g) = self.glyph(ch) else { continue };
            if g.w > 0.0 {
                let mut q = Quad::new(pen + g.bearing_x * k, y + g.bearing_y * k, g.w * k, g.h * k);
                q.uv = [g.x / self.atlas_w, g.y / self.atlas_h, (g.x + g.w) / self.atlas_w, (g.y + g.h) / self.atlas_h];
                q.tint = color;
                gfx.push(self.tex, q);
            }
            pen += g.advance * k;
        }
        let _ = self.ascent;
    }

    /// Draws text with a dark outline, as the original HUD does.
    pub fn draw_outlined(&self, gfx: &mut Gfx, text: &str, x: f32, y: f32, size: f32, color: [f32; 4], align: Align) {
        let o = (size / 16.0).max(1.0);
        let black = [0.0, 0.0, 0.0, color[3]];
        for (dx, dy) in [(-o, 0.0), (o, 0.0), (0.0, -o), (0.0, o), (-o, -o), (o, o), (-o, o), (o, -o)] {
            self.draw(gfx, text, x + dx, y + dy, size, black, align);
        }
        self.draw(gfx, text, x, y, size, color, align);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vcr() -> Option<Vec<u8>> {
        let dir = std::env::var("AYANAMI_ASSETS")
            .unwrap_or_else(|_| "/home/claude/ayanami-igpu/fnf-ayanamiengine/assets".to_string());
        std::fs::read(std::path::Path::new(&dir).join("fonts/vcr.ttf")).ok()
    }

    #[test]
    fn measures_text_proportionally() {
        let Some(ttf) = vcr() else { return };
        let Ok(mut gfx) = pollster::block_on(Gfx::new_headless()) else { return };
        let font = Font::new(&mut gfx, &ttf).unwrap();
        let a = font.measure("Score: 1234", 20.0);
        let b = font.measure("Score: 1234", 40.0);
        assert!(a > 0.0);
        assert!((b / a - 2.0).abs() < 1e-3);
        // A monospace font gives equal widths to different characters.
        assert!((font.measure("iiii", 20.0) - font.measure("WWWW", 20.0)).abs() < 1e-3);
        assert!(font.measure("", 20.0) == 0.0);
    }
}
