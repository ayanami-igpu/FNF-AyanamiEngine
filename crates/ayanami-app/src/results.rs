//! Results screen shown after a song ends or the player dies.

use crate::font::Align;
use crate::gfx::{VIRTUAL_H, VIRTUAL_W};
use crate::scene::{Button, Ctx, Nav, PointerPhase, ResultsData, Scene, Transition, UiEvent};

pub struct ResultsScene {
    data: ResultsData,
    retry: Button,
    menu: Button,
    selected: usize,
    age: f32,
}

impl ResultsScene {
    pub fn new(data: ResultsData) -> ResultsScene {
        ResultsScene {
            data,
            retry: Button::new(330.0, 590.0, 280.0, 80.0, "RETRY"),
            menu: Button::new(670.0, 590.0, 280.0, 80.0, "MENU"),
            selected: 1,
            age: 0.0,
        }
    }

    fn choose(&self, index: usize) -> Transition {
        if index == 0 {
            Transition::Play { song: self.data.song.clone(), difficulty: self.data.difficulty.clone() }
        } else {
            Transition::Menu
        }
    }
}

impl Scene for ResultsScene {
    fn event(&mut self, _ctx: &mut Ctx, ev: &UiEvent) -> Transition {
        match *ev {
            UiEvent::Nav(Nav::Left) | UiEvent::Nav(Nav::Right) => {
                self.selected = 1 - self.selected;
                Transition::None
            }
            UiEvent::Nav(Nav::Accept) => self.choose(self.selected),
            UiEvent::Nav(Nav::Back) => Transition::Menu,
            UiEvent::Pointer { phase: PointerPhase::Down, x, y, .. } => {
                if self.retry.contains(x, y) {
                    self.choose(0)
                } else if self.menu.contains(x, y) {
                    self.choose(1)
                } else {
                    Transition::None
                }
            }
            _ => Transition::None,
        }
    }

    fn update(&mut self, _ctx: &mut Ctx, dt: f32) -> Transition {
        self.age += dt;
        Transition::None
    }

    fn draw(&mut self, ctx: &mut Ctx) {
        let d = &self.data;
        ctx.gfx.begin(if d.died { [0.08, 0.0, 0.0, 1.0] } else { [0.04, 0.05, 0.14, 1.0] });
        let (gfx, font) = (&mut *ctx.gfx, ctx.font);
        let fade = (self.age * 3.0).min(1.0);
        let white = [1.0, 1.0, 1.0, fade];

        let title = if d.died { "GAME OVER" } else { "SONG CLEARED" };
        font.draw_outlined(gfx, title, VIRTUAL_W / 2.0, 50.0, 70.0, white, Align::Center);
        font.draw_outlined(gfx, &format!("{} - {}", d.song, d.difficulty), VIRTUAL_W / 2.0, 140.0, 34.0, white, Align::Center);

        let lines = [
            format!("Score: {}", d.score),
            format!("Accuracy: {:.2}% ({})", d.accuracy * 100.0, if d.rating_name.is_empty() { "?" } else { &d.rating_name }),
            format!("Misses: {}", d.misses),
            format!("Clear type: {}", if d.full_combo.is_empty() { "-" } else { &d.full_combo }),
            format!("Sick {}   Good {}   Bad {}   Shit {}", d.hits[0], d.hits[1], d.hits[2], d.hits[3]),
        ];
        for (i, line) in lines.iter().enumerate() {
            font.draw_outlined(gfx, line, VIRTUAL_W / 2.0, 220.0 + 62.0 * i as f32, 36.0, white, Align::Center);
        }
        if d.botplay {
            font.draw_outlined(gfx, "BOTPLAY - score not counted", VIRTUAL_W / 2.0, VIRTUAL_H - 150.0, 26.0, [1.0, 0.8, 0.3, fade], Align::Center);
        }
        self.retry.draw(gfx, font, self.selected == 0);
        self.menu.draw(gfx, font, self.selected == 1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn data() -> ResultsData {
        ResultsData {
            song: "Bopeebo".into(),
            difficulty: "Hard".into(),
            score: 100,
            misses: 0,
            accuracy: 1.0,
            rating_name: "Perfect!!".into(),
            full_combo: "SFC".into(),
            hits: [1, 0, 0, 0],
            died: false,
            botplay: false,
        }
    }

    #[test]
    fn retry_replays_the_same_chart() {
        let s = ResultsScene::new(data());
        assert_eq!(s.choose(0), Transition::Play { song: "Bopeebo".into(), difficulty: "Hard".into() });
        assert_eq!(s.choose(1), Transition::Menu);
    }
}
