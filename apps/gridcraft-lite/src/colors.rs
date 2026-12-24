//! Choosing a colour: the squares and the "More colors..." dialog the Ruztpi applications share,
//! under a button of the toolbar or a field of a dialog.

use ruztpi_dialog::{COLOR_HEIGHT, COLOR_WIDTH, ColorDialog, ColorOutcome, ColorPalette, Pick, standard_colors};

use crate::canvas::{Canvas, LIGHT, R, SELECT};
use crate::lang::tr;

const COLUMNS: usize = 8;
const BAR: i32 = 20;
const EDGE: i32 = 3;
/// What the engine calls no colour. Which one a field offers depends on what is coloured.
const NONE: [(&str, &str); 2] = [("Automatic", "auto"), ("No Fill", "none")];

enum Stage {
    Squares(Box<ColorPalette>),
    Any(Box<ColorDialog>),
}

/// What a picker came to: a colour is `#RRGGBB`, or the words for none of them.
#[derive(Debug, PartialEq)]
pub(crate) enum Picked {
    Nothing,
    Cancel,
    Color(String),
}

pub(crate) struct Picker {
    pub r: R,
    window: R,
    none: &'static str,
    current: Option<u32>,
    stage: Stage,
}

impl Picker {
    /// The squares under `below`, or above it where there is more room. `now` is a colour as
    /// [`Picked::Color`] has it.
    pub fn new(none: &'static str, now: &str, below: R, window: R) -> Self {
        let current = rgb(now);
        let palette = ColorPalette::new(&standard_colors(), COLUMNS, current).with_none(tr(none)).with_more();
        let (w, h) = palette.size();
        let y = if below.bottom() + h <= window.bottom() { below.bottom() } else { (below.y - h).max(window.y) };
        let x = below.x.min(window.right() - w).max(window.x);
        Self { r: R::new(x, y, w, h), window, none, current, stage: Stage::Squares(Box::new(palette)) }
    }

    fn took(&mut self, pick: Pick) -> Picked {
        match pick {
            Pick::Stay => Picked::Nothing,
            Pick::Cancel => Picked::Cancel,
            Pick::Color(color) => Picked::Color(text(color)),
            Pick::NoColor => Picked::Color(self.none.to_owned()),
            Pick::More => {
                self.stage = Stage::Any(Box::new(ColorDialog::new(self.current.unwrap_or(0))));
                let (w, h) = (COLOR_WIDTH + 2 * EDGE, COLOR_HEIGHT + BAR + 2 * EDGE);
                let middle = |room: i32, size: i32| ((room - size) / 2).max(0);
                self.r = R::new(self.window.x + middle(self.window.w, w), self.window.y + middle(self.window.h, h), w, h);
                Picked::Nothing
            }
        }
    }

    /// Where the shared part starts inside our frame.
    fn corner(&self) -> (i32, i32) {
        match self.stage {
            Stage::Squares(_) => (self.r.x, self.r.y),
            Stage::Any(_) => (self.r.x + EDGE, self.r.y + EDGE + BAR),
        }
    }

    pub fn key(&mut self, symbol: u32) -> Picked {
        match &mut self.stage {
            Stage::Squares(palette) => {
                let pick = palette.key(symbol);
                self.took(pick)
            }
            Stage::Any(dialog) => outcome(dialog.key(symbol)),
        }
    }

    /// A press beside the squares closes them. The dialog stays until it is answered.
    pub fn press(&mut self, x: i32, y: i32) -> Picked {
        let (left, top) = self.corner();
        match &mut self.stage {
            Stage::Squares(_) if !self.r.has(x, y) => return Picked::Cancel,
            Stage::Squares(_) => {}
            Stage::Any(dialog) => dialog.press(x - left, y - top),
        }
        Picked::Nothing
    }

    /// True if there is something new to draw.
    pub fn motion(&mut self, x: i32, y: i32, dragged: bool) -> bool {
        let (left, top) = self.corner();
        match &mut self.stage {
            Stage::Squares(palette) => palette.motion(x - left, y - top),
            Stage::Any(dialog) => {
                if dragged {
                    dialog.motion(x - left, y - top);
                }
                dragged
            }
        }
    }

    pub fn release(&mut self, x: i32, y: i32) -> Picked {
        let (left, top) = self.corner();
        match &mut self.stage {
            Stage::Squares(palette) => {
                let pick = palette.release(x - left, y - top);
                self.took(pick)
            }
            Stage::Any(dialog) => outcome(dialog.release(x - left, y - top)),
        }
    }

    pub fn draw(&mut self, c: &mut Canvas) {
        let (left, top) = self.corner();
        match &mut self.stage {
            Stage::Squares(palette) => c.paste(self.r, palette.render()),
            Stage::Any(dialog) => {
                c.raised(self.r);
                c.fill(R::new(self.r.x + EDGE, self.r.y + EDGE, self.r.w - 2 * EDGE, BAR - 2), SELECT);
                c.styled(self.r.x + 9, self.r.y + EDGE, dialog.title(), LIGHT, true);
                c.paste(R::new(left, top, COLOR_WIDTH, COLOR_HEIGHT), dialog.render());
            }
        }
    }
}

fn outcome(outcome: ColorOutcome) -> Picked {
    match outcome {
        ColorOutcome::Stay => Picked::Nothing,
        ColorOutcome::Cancel => Picked::Cancel,
        ColorOutcome::Accept(color) => Picked::Color(text(color)),
    }
}

/// A colour as the engine reads it.
pub(crate) fn text(color: u32) -> String {
    format!("#{color:06X}")
}

pub(crate) fn rgb(text: &str) -> Option<u32> {
    u32::from_str_radix(text.strip_prefix('#')?, 16).ok()
}

/// What the engine's commands take for a chosen colour.
pub(crate) fn param(text: &str) -> &str {
    NONE.iter().find(|n| n.0 == text).map_or(text, |n| n.1)
}

/// The colour in words, or its number if it has no name.
pub(crate) fn name(text: &str) -> String {
    let known = rgb(text).and_then(|c| standard_colors().into_iter().find(|s| s.0 == c));
    known.map_or_else(|| tr(text).to_owned(), |s| s.1.to_owned())
}

#[cfg(test)]
mod tests {
    use super::{Picked, Picker};
    use crate::canvas::R;
    use crate::form::{DOWN, ENTER, ESCAPE, UP};

    const WINDOW: R = R { x: 0, y: 0, w: 640, h: 480 };

    fn inside(outer: R, r: R) -> bool {
        outer.cut(r) == r
    }

    #[test]
    fn squares_stay_in_the_window_and_close_beside_them() {
        let low = R::new(630, 460, 20, 20);
        let mut p = Picker::new("No Fill", "", low, WINDOW);
        assert!(inside(WINDOW, p.r) && !p.r.has(low.x, low.y));
        assert_eq!(p.press(p.r.x + 5, p.r.y + 5), Picked::Nothing);
        assert_eq!(p.press(p.r.x - 5, p.r.y), Picked::Cancel);
    }

    #[test]
    fn the_keyboard_reaches_no_colour_a_square_and_any_other_colour() {
        let new = || Picker::new("No Fill", "#123456", R::new(0, 0, 20, 20), WINDOW);
        let mut p = new();
        p.key(DOWN);
        assert!(matches!(p.key(ENTER), Picked::Color(c) if c.starts_with('#')));
        let mut p = new();
        p.key(DOWN);
        p.key(UP);
        assert_eq!(p.key(ENTER), Picked::Color("No Fill".to_owned()));
        let mut p = new();
        p.key(crate::form::END);
        assert_eq!(p.key(ENTER), Picked::Nothing);
        assert!(inside(WINDOW, p.r));
        assert_eq!(p.key(ENTER), Picked::Color("#123456".to_owned()), "the dialog starts with the colour in use");
        assert_eq!(p.key(ESCAPE), Picked::Cancel);
    }
}
