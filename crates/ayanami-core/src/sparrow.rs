//! Sparrow / Starling texture atlas (`.xml`) parser.
//!
//! Port of the atlas loading used by `Paths.getSparrowAtlas`. Each `SubTexture`
//! is one animation frame; frames that share a prefix (`"BF idle dance0000"`,
//! `"BF idle dance0001"`, ...) form an animation.

use std::fmt;

/// One frame of an atlas.
#[derive(Debug, Clone, PartialEq)]
pub struct Frame {
    pub name: String,
    /// Region inside the texture in pixels.
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    /// Trimmed padding: the frame is drawn offset by `(-frame_x, -frame_y)`.
    pub frame_x: f32,
    pub frame_y: f32,
    /// Untrimmed size of the frame.
    pub frame_w: f32,
    pub frame_h: f32,
    /// The region is stored rotated by 90 degrees (counter-clockwise).
    pub rotated: bool,
}

/// A parsed atlas.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Atlas {
    pub image_path: String,
    pub frames: Vec<Frame>,
}

#[derive(Debug)]
pub struct AtlasError(pub String);

impl fmt::Display for AtlasError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "invalid atlas: {}", self.0)
    }
}

impl std::error::Error for AtlasError {}

fn attr_f32(node: &roxmltree::Node<'_, '_>, name: &str) -> Option<f32> {
    node.attribute(name).and_then(|v| v.trim().parse::<f32>().ok())
}

impl Atlas {
    /// Parses a Sparrow XML document (a leading byte order mark is accepted).
    pub fn parse(xml: &str) -> Result<Atlas, AtlasError> {
        let xml = sanitize_xml(xml.trim_start_matches('\u{feff}'));
        let doc = roxmltree::Document::parse(&xml).map_err(|e| AtlasError(e.to_string()))?;
        let root = doc.root_element();
        if !root.has_tag_name("TextureAtlas") {
            return Err(AtlasError("root element is not TextureAtlas".into()));
        }

        let mut frames = Vec::new();
        for node in root.children().filter(|n| n.has_tag_name("SubTexture")) {
            let (Some(x), Some(y), Some(w), Some(h)) = (
                attr_f32(&node, "x"),
                attr_f32(&node, "y"),
                attr_f32(&node, "width"),
                attr_f32(&node, "height"),
            ) else {
                continue;
            };
            let frame_x = attr_f32(&node, "frameX").unwrap_or(0.0);
            let frame_y = attr_f32(&node, "frameY").unwrap_or(0.0);
            frames.push(Frame {
                name: node.attribute("name").unwrap_or_default().to_string(),
                x,
                y,
                w,
                h,
                frame_x,
                frame_y,
                frame_w: attr_f32(&node, "frameWidth").unwrap_or(w),
                frame_h: attr_f32(&node, "frameHeight").unwrap_or(h),
                rotated: node.attribute("rotated") == Some("true"),
            });
        }

        Ok(Atlas {
            image_path: root.attribute("imagePath").unwrap_or_default().to_string(),
            frames,
        })
    }

    /// Frame indices whose name starts with `prefix`, ordered by their trailing
    /// frame number. Port of `FlxAtlasFrames.getByPrefix`.
    pub fn frames_by_prefix(&self, prefix: &str) -> Vec<usize> {
        let mut found: Vec<(usize, i64)> = self
            .frames
            .iter()
            .enumerate()
            .filter(|(_, f)| f.name.starts_with(prefix))
            .map(|(i, f)| (i, trailing_number(&f.name[prefix.len()..])))
            .collect();
        found.sort_by_key(|&(i, n)| (n, i));
        found.into_iter().map(|(i, _)| i).collect()
    }

    /// Frames of an animation addressed by prefix and explicit indices. Port of
    /// `FlxAnimationController.addByIndices`: index `n` selects the frame named
    /// `prefix + zero-padded n`.
    pub fn frames_by_indices(&self, prefix: &str, indices: &[usize]) -> Vec<usize> {
        let ordered = self.frames_by_prefix(prefix);
        indices.iter().filter_map(|&n| self.find_numbered(prefix, n).or_else(|| ordered.get(n).copied())).collect()
    }

    fn find_numbered(&self, prefix: &str, n: usize) -> Option<usize> {
        self.frames.iter().position(|f| {
            f.name
                .strip_prefix(prefix)
                .map_or(false, |rest| !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit()) && trailing_number(rest) == n as i64)
        })
    }
}

/// Repairs the XML flaws found in real atlases so a strict parser accepts them.
///
/// Real files contain frame names such as `"& bold instance 10000"` and
/// `"< bold instance 10000"` (the font's symbol glyphs) with unescaped `&` and
/// `<` inside attribute values. The original engine's lenient XML parser accepts
/// them. This scanner tracks whether it is inside a tag and inside a quoted
/// value, escapes `<` only inside quotes, and escapes any `&` that does not
/// start a valid entity.
fn sanitize_xml(xml: &str) -> std::borrow::Cow<'_, str> {
    fn starts_entity(rest: &str) -> bool {
        let Some(end) = rest.find(';') else { return false };
        let body = &rest[..end];
        if body.is_empty() || body.len() > 10 {
            return false;
        }
        if let Some(num) = body.strip_prefix('#') {
            return match num.strip_prefix(['x', 'X']) {
                Some(hex) => !hex.is_empty() && hex.chars().all(|c| c.is_ascii_hexdigit()),
                None => !num.is_empty() && num.chars().all(|c| c.is_ascii_digit()),
            };
        }
        matches!(body, "amp" | "lt" | "gt" | "quot" | "apos")
    }

    if !xml.contains('&') && !xml.contains("=\"<") && !xml.contains(" <") {
        // Fast path: nothing that could need repair.
        if !has_lt_in_quotes(xml) {
            return std::borrow::Cow::Borrowed(xml);
        }
    }

    let mut out = String::with_capacity(xml.len() + 32);
    let mut in_tag = false;
    let mut quote: Option<char> = None;
    for (i, ch) in xml.char_indices() {
        match ch {
            '&' if !starts_entity(&xml[i + 1..]) => out.push_str("&amp;"),
            '<' if quote.is_some() => out.push_str("&lt;"),
            '<' if !in_tag => {
                in_tag = true;
                out.push(ch);
            }
            '>' if in_tag && quote.is_none() => {
                in_tag = false;
                out.push(ch);
            }
            '"' | '\'' if in_tag => {
                match quote {
                    None => quote = Some(ch),
                    Some(q) if q == ch => quote = None,
                    _ => {}
                }
                out.push(ch);
            }
            _ => out.push(ch),
        }
    }
    std::borrow::Cow::Owned(out)
}

/// Cheap check used by the fast path of [`sanitize_xml`].
fn has_lt_in_quotes(xml: &str) -> bool {
    let mut in_tag = false;
    let mut quote: Option<char> = None;
    for ch in xml.chars() {
        match ch {
            '<' if quote.is_some() => return true,
            '<' => in_tag = true,
            '>' if quote.is_none() => in_tag = false,
            '"' | '\'' if in_tag => match quote {
                None => quote = Some(ch),
                Some(q) if q == ch => quote = None,
                _ => {}
            },
            _ => {}
        }
    }
    false
}

fn trailing_number(s: &str) -> i64 {
    let digits: String = s.chars().rev().take_while(char::is_ascii_digit).collect::<Vec<_>>().into_iter().rev().collect();
    digits.parse().unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const XML: &str = "\u{feff}<?xml version=\"1.0\" encoding=\"utf-8\"?>\
<TextureAtlas imagePath=\"x.png\">\
<SubTexture name=\"BF idle dance0001\" x=\"10\" y=\"0\" width=\"5\" height=\"5\" frameX=\"-2\" frameY=\"-3\" frameWidth=\"9\" frameHeight=\"9\"/>\
<SubTexture name=\"BF idle dance0000\" x=\"0\" y=\"0\" width=\"5\" height=\"5\"/>\
<SubTexture name=\"BF NOTE LEFT0000\" x=\"0\" y=\"10\" width=\"4\" height=\"4\" rotated=\"true\"/>\
<SubTexture name=\"BF idle dance0002\" x=\"20\" y=\"0\" width=\"5\" height=\"5\"/>\
</TextureAtlas>";

    #[test]
    fn parses_frames_and_attributes() {
        let a = Atlas::parse(XML).unwrap();
        assert_eq!(a.image_path, "x.png");
        assert_eq!(a.frames.len(), 4);
        assert_eq!(a.frames[0].frame_x, -2.0);
        assert_eq!(a.frames[0].frame_w, 9.0);
        // Untrimmed frames default to their own size.
        assert_eq!(a.frames[1].frame_w, 5.0);
        assert!(a.frames[2].rotated);
    }

    #[test]
    fn prefix_orders_by_frame_number() {
        let a = Atlas::parse(XML).unwrap();
        assert_eq!(a.frames_by_prefix("BF idle dance"), vec![1, 0, 3]);
        assert_eq!(a.frames_by_prefix("BF NOTE LEFT"), vec![2]);
        assert!(a.frames_by_prefix("nothing").is_empty());
    }

    #[test]
    fn indices_select_numbered_frames() {
        let a = Atlas::parse(XML).unwrap();
        assert_eq!(a.frames_by_indices("BF idle dance", &[2, 0]), vec![3, 1]);
    }

    #[test]
    fn tolerates_bare_symbols_but_keeps_real_entities() {
        let xml = "<TextureAtlas imagePath=\"a.png\">\
<SubTexture name=\"& bold instance 10000\" x=\"1\" y=\"2\" width=\"3\" height=\"4\"/>\
<SubTexture name=\"a &amp; b &#38; c\" x=\"1\" y=\"2\" width=\"3\" height=\"4\"/>\
<SubTexture name=\"< bold instance 10000\" x=\"1\" y=\"2\" width=\"3\" height=\"4\"/>\
</TextureAtlas>";
        let a = Atlas::parse(xml).unwrap();
        assert_eq!(a.frames[0].name, "& bold instance 10000");
        assert_eq!(a.frames[1].name, "a & b & c");
        assert_eq!(a.frames[2].name, "< bold instance 10000");
        assert_eq!(a.frames.len(), 3);
    }

    #[test]
    fn rejects_wrong_root() {
        assert!(Atlas::parse("<foo/>").is_err());
        assert!(Atlas::parse("not xml").is_err());
    }
}
