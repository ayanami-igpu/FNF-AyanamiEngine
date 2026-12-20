//! Freeplay menu with the quick options. Works with keyboard, mouse and touch.
//!
//! Simplified port of `FreeplayState` and the options screens: a scrolling song
//! list, a difficulty selector and the toggles that matter for playing.

use ayanami_core::paths::{chart_path, DEFAULT_DIFFICULTIES};
use ayanami_core::week::{parse_week_list, Week};

use crate::font::Align;
use crate::gfx::{VIRTUAL_H, VIRTUAL_W};
use crate::scene::{Button, Ctx, Nav, PointerPhase, Scene, Transition, UiEvent};

const ROW_H: f32 = 84.0;
const LIST_X: f32 = 50.0;
const LIST_W: f32 = 700.0;
const LIST_TOP: f32 = 110.0;
const LIST_BOTTOM: f32 = VIRTUAL_H - 20.0;
/// Pointer travel (virtual pixels) after which a press becomes a drag.
const DRAG_THRESHOLD: f32 = 14.0;

#[derive(Clone)]
struct Entry {
    song: String,
    icon: String,
    color: [f32; 3],
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Toggle {
    DownScroll,
    MiddleScroll,
    GhostTapping,
    Botplay,
    Practice,
}

const TOGGLES: [(Toggle, &str); 5] = [
    (Toggle::DownScroll, "Downscroll"),
    (Toggle::MiddleScroll, "Middlescroll"),
    (Toggle::GhostTapping, "Ghost tapping"),
    (Toggle::Botplay, "Botplay"),
    (Toggle::Practice, "Practice mode"),
];

pub struct MenuScene {
    entries: Vec<Entry>,
    selected: usize,
    difficulty: usize,
    /// Scroll offset of the list in pixels.
    scroll: f32,
    drag: Option<Drag>,
    play: Button,
    diff_left: Button,
    diff_right: Button,
    speed_down: Button,
    speed_up: Button,
    toggle_buttons: Vec<Button>,
    message: Option<String>,
}

struct Drag {
    id: u64,
    start_y: f32,
    last_y: f32,
    scroll_at_start: f32,
    moved: bool,
}

impl MenuScene {
    pub fn new(ctx: &mut Ctx) -> MenuScene {
        let entries = Self::load_entries(ctx);
        let message = entries.is_empty().then(|| "No songs found in the weeks folder".to_string());
        let toggle_buttons = (0..TOGGLES.len())
            .map(|i| Button::new(800.0, 228.0 + 60.0 * i as f32, 430.0, 52.0, TOGGLES[i].1))
            .collect();
        let mut menu = MenuScene {
            entries,
            selected: 0,
            difficulty: 1,
            scroll: 0.0,
            drag: None,
            play: Button::new(800.0, 600.0, 430.0, 90.0, "PLAY"),
            diff_left: Button::new(800.0, 130.0, 70.0, 70.0, "<"),
            diff_right: Button::new(1160.0, 130.0, 70.0, 70.0, ">"),
            speed_down: Button::new(1090.0, 570.0, 60.0, 0.0, "-"),
            speed_up: Button::new(1170.0, 570.0, 60.0, 0.0, "+"),
            toggle_buttons,
            message,
        };
        // Speed controls sit under the toggles, above the play button.
        menu.speed_down = Button::new(1100.0, 540.0, 60.0, 40.0, "-");
        menu.speed_up = Button::new(1170.0, 540.0, 60.0, 40.0, "+");
        menu.clamp_scroll();
        menu
    }

    fn load_entries(ctx: &Ctx) -> Vec<Entry> {
        let list = ctx.assets.read_string("weeks/weekList.txt").map(|t| parse_week_list(&t)).unwrap_or_default();
        let mut entries = Vec::new();
        for name in list {
            let Some(week) = ctx.assets.read_string(&format!("weeks/{name}.json")).and_then(|t| Week::parse(&t).ok()) else {
                log::warn!("week '{name}' could not be read");
                continue;
            };
            if week.hide_freeplay {
                continue;
            }
            for s in week.songs {
                let color = [f32::from(s.color[0]) / 255.0, f32::from(s.color[1]) / 255.0, f32::from(s.color[2]) / 255.0];
                entries.push(Entry { song: s.name, icon: s.icon, color });
            }
        }
        // Only list songs whose chart is actually installed.
        entries.retain(|e| DEFAULT_DIFFICULTIES.iter().any(|d| ctx.assets.exists(&chart_path(&e.song, d))));
        entries
    }

    fn difficulty_name(&self) -> &'static str {
        DEFAULT_DIFFICULTIES[self.difficulty]
    }

    fn max_scroll(&self) -> f32 {
        (self.entries.len() as f32 * ROW_H - (LIST_BOTTOM - LIST_TOP)).max(0.0)
    }

    fn clamp_scroll(&mut self) {
        self.scroll = self.scroll.clamp(0.0, self.max_scroll());
    }

    fn select(&mut self, index: usize) {
        if self.entries.is_empty() {
            return;
        }
        self.selected = index.min(self.entries.len() - 1);
        // Keep the selection visible.
        let top = self.selected as f32 * ROW_H;
        let view = LIST_BOTTOM - LIST_TOP;
        if top < self.scroll {
            self.scroll = top;
        } else if top + ROW_H > self.scroll + view {
            self.scroll = top + ROW_H - view;
        }
        self.clamp_scroll();
    }

    fn start(&mut self, ctx: &mut Ctx) -> Transition {
        let Some(entry) = self.entries.get(self.selected) else { return Transition::None };
        let difficulty = self.difficulty_name();
        if !ctx.assets.exists(&chart_path(&entry.song, difficulty)) {
            self.message = Some(format!("{} has no {difficulty} chart", entry.song));
            return Transition::None;
        }
        self.message = None;
        Transition::Play { song: entry.song.clone(), difficulty: difficulty.to_string() }
    }

    fn change_difficulty(&mut self, delta: i32) {
        let n = DEFAULT_DIFFICULTIES.len() as i32;
        self.difficulty = (self.difficulty as i32 + delta).rem_euclid(n) as usize;
    }

    fn toggle_value(settings: &ayanami_core::Settings, t: Toggle) -> bool {
        match t {
            Toggle::DownScroll => settings.down_scroll,
            Toggle::MiddleScroll => settings.middle_scroll,
            Toggle::GhostTapping => settings.ghost_tapping,
            Toggle::Botplay => settings.gameplay.botplay,
            Toggle::Practice => settings.gameplay.practice,
        }
    }

    fn flip(settings: &mut ayanami_core::Settings, t: Toggle) {
        match t {
            Toggle::DownScroll => settings.down_scroll = !settings.down_scroll,
            Toggle::MiddleScroll => settings.middle_scroll = !settings.middle_scroll,
            Toggle::GhostTapping => settings.ghost_tapping = !settings.ghost_tapping,
            Toggle::Botplay => settings.gameplay.botplay = !settings.gameplay.botplay,
            Toggle::Practice => settings.gameplay.practice = !settings.gameplay.practice,
        }
    }

    fn tap(&mut self, ctx: &mut Ctx, x: f32, y: f32) -> Transition {
        if self.play.contains(x, y) {
            return self.start(ctx);
        }
        if self.diff_left.contains(x, y) {
            self.change_difficulty(-1);
        } else if self.diff_right.contains(x, y) {
            self.change_difficulty(1);
        } else if self.speed_down.contains(x, y) {
            let s = &mut ctx.settings.gameplay.scroll_speed;
            *s = ((*s - 0.1) * 10.0).round() / 10.0;
            *s = s.max(0.5);
        } else if self.speed_up.contains(x, y) {
            let s = &mut ctx.settings.gameplay.scroll_speed;
            *s = ((*s + 0.1) * 10.0).round() / 10.0;
            *s = s.min(4.0);
        } else if let Some(i) = self.toggle_buttons.iter().position(|b| b.contains(x, y)) {
            Self::flip(ctx.settings, TOGGLES[i].0);
        } else if (LIST_X..=LIST_X + LIST_W).contains(&x) && (LIST_TOP..=LIST_BOTTOM).contains(&y) {
            let index = ((y - LIST_TOP + self.scroll) / ROW_H) as usize;
            if index < self.entries.len() {
                if index == self.selected {
                    return self.start(ctx);
                }
                self.select(index);
            }
        }
        Transition::None
    }
}

impl Scene for MenuScene {
    fn event(&mut self, ctx: &mut Ctx, ev: &UiEvent) -> Transition {
        match *ev {
            UiEvent::Nav(nav) => match nav {
                Nav::Up => {
                    self.select(self.selected.saturating_sub(1));
                    Transition::None
                }
                Nav::Down => {
                    self.select(self.selected + 1);
                    Transition::None
                }
                Nav::Left => {
                    self.change_difficulty(-1);
                    Transition::None
                }
                Nav::Right => {
                    self.change_difficulty(1);
                    Transition::None
                }
                Nav::Accept => self.start(ctx),
                Nav::Back => Transition::Quit,
            },
            UiEvent::Pointer { phase, id, x, y } => match phase {
                PointerPhase::Down => {
                    if self.drag.is_none() {
                        self.drag = Some(Drag { id, start_y: y, last_y: y, scroll_at_start: self.scroll, moved: false });
                    }
                    // Taps on buttons act on press; list rows act on release so that a drag can scroll.
                    if !(LIST_X..=LIST_X + LIST_W).contains(&x) {
                        self.drag = None;
                        return self.tap(ctx, x, y);
                    }
                    Transition::None
                }
                PointerPhase::Move => {
                    if let Some(d) = self.drag.as_mut().filter(|d| d.id == id) {
                        d.last_y = y;
                        if (y - d.start_y).abs() > DRAG_THRESHOLD {
                            d.moved = true;
                        }
                        if d.moved {
                            self.scroll = d.scroll_at_start - (y - d.start_y);
                            self.clamp_scroll();
                        }
                    }
                    Transition::None
                }
                PointerPhase::Up => {
                    let Some(d) = self.drag.take().filter(|d| d.id == id) else { return Transition::None };
                    if d.moved {
                        Transition::None
                    } else {
                        self.tap(ctx, x, y)
                    }
                }
            },
            UiEvent::Blur => {
                self.drag = None;
                Transition::None
            }
        }
    }

    fn update(&mut self, _ctx: &mut Ctx, _dt: f32) -> Transition {
        Transition::None
    }

    fn draw(&mut self, ctx: &mut Ctx) {
        let background = self.entries.get(self.selected).map_or([0.2, 0.2, 0.3], |e| e.color);
        ctx.gfx.begin([background[0] * 0.6, background[1] * 0.6, background[2] * 0.6, 1.0]);
        let (gfx, font) = (&mut *ctx.gfx, ctx.font);

        font.draw_outlined(gfx, "FREEPLAY", LIST_X, 30.0, 52.0, [1.0; 4], Align::Left);

        // Song list. Rows outside of the list area are skipped instead of clipped.
        for (i, e) in self.entries.iter().enumerate() {
            let y = LIST_TOP + i as f32 * ROW_H - self.scroll;
            if y < LIST_TOP - ROW_H || y > LIST_BOTTOM {
                continue;
            }
            let selected = i == self.selected;
            if selected {
                gfx.rect(LIST_X - 10.0, y, LIST_W + 20.0, ROW_H - 10.0, [1.0, 1.0, 1.0, 0.25]);
            }
            let alpha = if selected { 1.0 } else { 0.6 };
            font.draw_outlined(gfx, &e.song, LIST_X + 20.0, y + 12.0, 40.0, [1.0, 1.0, 1.0, alpha], Align::Left);
            if let Some(sheet) = ctx.res.image(gfx, ctx.assets, &format!("icons/icon-{}", e.icon)) {
                let (w, h) = sheet.frame_size(0);
                // Icon sheets hold two 150 px frames side by side; show the first.
                let frames = (w / 150.0).max(1.0);
                let size = 70.0;
                let mut q = crate::gfx::Quad::new(LIST_X + LIST_W - size - 10.0, y + 2.0, size, size * (h / 150.0));
                q.uv = [0.0, 0.0, 1.0 / frames, 1.0];
                q.tint[3] = alpha;
                gfx.push(sheet.tex, q);
            }
        }
        // Mask rows that scrolled into the header (cheap alternative to scissoring).
        let (bg, _) = (background, ());
        gfx.rect(0.0, 0.0, VIRTUAL_W * 0.62, LIST_TOP - 4.0, [bg[0] * 0.6, bg[1] * 0.6, bg[2] * 0.6, 1.0]);
        font.draw_outlined(gfx, "FREEPLAY", LIST_X, 30.0, 52.0, [1.0; 4], Align::Left);

        // Side panel.
        let diff = self.difficulty_name().to_uppercase();
        self.diff_left.draw(gfx, font, false);
        self.diff_right.draw(gfx, font, false);
        font.draw_outlined(gfx, &diff, 1015.0, 140.0, 44.0, [1.0; 4], Align::Center);
        for (i, b) in self.toggle_buttons.iter().enumerate() {
            let on = Self::toggle_value(ctx.settings, TOGGLES[i].0);
            let label = format!("{}: {}", TOGGLES[i].1, if on { "ON" } else { "OFF" });
            Button::new(b.x, b.y, b.w, b.h, label).draw(gfx, font, on);
        }
        font.draw_outlined(gfx, &format!("Speed x{:.1}", ctx.settings.gameplay.scroll_speed), 800.0, 542.0, 30.0, [1.0; 4], Align::Left);
        self.speed_down.draw(gfx, font, false);
        self.speed_up.draw(gfx, font, false);
        self.play.draw(gfx, font, true);

        if let Some(m) = &self.message {
            font.draw_outlined(gfx, m, VIRTUAL_W / 2.0, VIRTUAL_H - 40.0, 26.0, [1.0, 0.5, 0.5, 1.0], Align::Center);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn difficulty_wraps_around() {
        let mut m = MenuScene {
            entries: Vec::new(),
            selected: 0,
            difficulty: 0,
            scroll: 0.0,
            drag: None,
            play: Button::new(0.0, 0.0, 1.0, 1.0, ""),
            diff_left: Button::new(0.0, 0.0, 1.0, 1.0, ""),
            diff_right: Button::new(0.0, 0.0, 1.0, 1.0, ""),
            speed_down: Button::new(0.0, 0.0, 1.0, 1.0, ""),
            speed_up: Button::new(0.0, 0.0, 1.0, 1.0, ""),
            toggle_buttons: Vec::new(),
            message: None,
        };
        m.change_difficulty(-1);
        assert_eq!(m.difficulty_name(), "Hard");
        m.change_difficulty(1);
        assert_eq!(m.difficulty_name(), "Easy");
    }

    #[test]
    fn toggles_flip_settings() {
        let mut s = ayanami_core::Settings::default();
        assert!(!MenuScene::toggle_value(&s, Toggle::Botplay));
        MenuScene::flip(&mut s, Toggle::Botplay);
        assert!(s.gameplay.botplay);
        MenuScene::flip(&mut s, Toggle::DownScroll);
        assert!(s.down_scroll);
    }
}
