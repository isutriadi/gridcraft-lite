//! Function names offered while a formula is typed, and ranges picked on the sheet for a dialog.
use gridcraft_core::{CellRef, RangeRef};
use serde_json::json;

use crate::app::App;
use crate::canvas::{Canvas, INK, LIGHT, R, SELECT, SHADE};
use crate::form::{self, LINE_H};
use crate::grid::Hit;

/// Most names shown at once.
const ROWS: usize = 8;
const WIDTH: i32 = 190;

#[derive(Default)]
pub(crate) struct Suggest {
    /// Every function, read once.
    all: Vec<String>,
    /// The names that start as the word at the caret does.
    items: Vec<String>,
    sel: usize,
    /// Where the word starts and what it holds.
    word: (usize, String),
    /// The word Escape closed the list for.
    closed: Option<(usize, String)>,
    pub r: R,
}

impl Suggest {
    pub fn open(&self) -> bool {
        !self.r.empty()
    }

    fn top(&self) -> usize {
        (self.sel + 1).saturating_sub(ROWS)
    }

    fn at(&self, x: i32, y: i32) -> Option<usize> {
        let row = usize::try_from((y - self.r.y - 2) / LINE_H).ok()?;
        Some(self.top() + row).filter(|i| self.r.has(x, y) && *i < self.items.len())
    }

    pub fn draw(&self, c: &mut Canvas) {
        c.fill(self.r, LIGHT);
        c.edge(self.r, SHADE, INK);
        for (row, (i, name)) in self.items.iter().enumerate().skip(self.top()).take(ROWS).enumerate() {
            let line = R::new(self.r.x + 2, self.r.y + 2 + row as i32 * LINE_H, self.r.w - 4, LINE_H);
            if i == self.sel {
                c.fill(line, SELECT);
            }
            c.text(line.x + 4, line.y, name, if i == self.sel { LIGHT } else { INK });
        }
    }
}

/// The names that start with `word`, unless it is the only one and already whole.
fn matching(all: &[String], word: &str) -> Vec<String> {
    let word = word.to_ascii_uppercase();
    let found: Vec<String> = all.iter().filter(|n| n.starts_with(&word)).cloned().collect();
    if found.len() == 1 && found[0] == word { Vec::new() } else { found }
}

impl App {
    /// Bring the list in line with what is typed.
    pub(crate) fn offer_names(&mut self) {
        let word = self.edit.as_ref().filter(|_| self.form.is_none() && self.popup.is_none()).and_then(|e| e.name_at_caret());
        let word = word.unwrap_or_default();
        if word != self.suggest.word {
            if self.suggest.all.is_empty() && !word.1.is_empty() {
                let list = self.s.execute("formulas.functions", json!({})).unwrap_or_default();
                let names = list.as_array().into_iter().flatten().filter_map(|f| f["name"].as_str().map(str::to_owned));
                self.suggest.all = names.collect();
                // Short names first: they are the everyday ones.
                self.suggest.all.sort_unstable_by(|a, b| (a.len(), a).cmp(&(b.len(), b)));
            }
            self.suggest.items = if word.1.is_empty() { Vec::new() } else { matching(&self.suggest.all, &word.1) };
            self.suggest.sel = 0;
            self.suggest.word = word;
        }
        let r = self.names_place();
        if r != self.suggest.r {
            let old = std::mem::replace(&mut self.suggest.r, r);
            self.mark(old);
        }
        self.mark(r);
    }

    /// Under the text being typed, or over it at the foot of the window.
    fn names_place(&self) -> R {
        let closed = self.suggest.closed.as_ref() == Some(&self.suggest.word);
        let Some(edit) = self.edit.as_ref().filter(|_| !self.suggest.items.is_empty() && !closed) else { return R::default() };
        let under = if edit.in_bar { self.formula_rect() } else { self.edit_box() };
        if under.empty() {
            return R::default();
        }
        let h = self.suggest.items.len().min(ROWS) as i32 * LINE_H + 4;
        let x = if edit.in_bar { self.bar_text().x } else { under.x };
        let y = if under.bottom() + h <= self.c.h { under.bottom() } else { under.y - h };
        R::new(x.min(self.c.w - WIDTH).max(0), y, WIDTH.min(self.c.w), h)
    }

    /// Write the chosen name and its opening parenthesis in place of the word.
    fn take_name(&mut self, i: usize) {
        let (from, Some(name)) = (self.suggest.word.0, self.suggest.items.get(i)) else { return };
        let Some(edit) = &mut self.edit else { return };
        (edit.mark, edit.caret) = (from, edit.caret.max(from));
        edit.insert(&format!("{name}("));
        self.touched = true;
    }

    /// A key while the list is open. False when the list has no use for it.
    pub(crate) fn names_key(&mut self, key: u32) -> bool {
        if !self.suggest.open() {
            return false;
        }
        let n = self.suggest.items.len();
        match key {
            form::UP => self.suggest.sel = (self.suggest.sel + n - 1) % n,
            form::DOWN => self.suggest.sel = (self.suggest.sel + 1) % n,
            form::TAB => self.take_name(self.suggest.sel),
            form::ESCAPE => self.suggest.closed = Some(self.suggest.word.clone()),
            _ => return false,
        }
        self.touched = true;
        true
    }

    /// A click on a name takes it.
    pub(crate) fn press_name(&mut self, x: i32, y: i32) -> bool {
        let Some(i) = self.suggest.at(x, y) else { return false };
        self.take_name(i);
        true
    }

    /// The dialog field a click on the sheet writes a range into.
    fn range_field(&mut self) -> Option<&mut form::Field> {
        const RANGES: [&str; 13] = [
            "range",
            "reference",
            "source",
            "criteria",
            "copyTo",
            "area",
            "changing",
            "set",
            "objective",
            "variables",
            "results",
            "rowInput",
            "columnInput",
        ];
        self.form.as_mut()?.focused().filter(|f| RANGES.contains(&f.id) && f.is_text())
    }

    /// A press on the sheet beside an open dialog. True when it picked a cell.
    pub(crate) fn pick_cell(&mut self, x: i32, y: i32) -> bool {
        if self.form.as_ref().is_none_or(|f| f.extent().has(x, y)) || !self.grid.cells().has(x, y) {
            return false;
        }
        let Some(Hit::Cell(at)) = self.grid.hit(x, y) else { return false };
        if self.range_field().is_none() {
            return false;
        }
        self.picking = Some(at);
        self.write_range(at, at);
        true
    }

    /// The mouse moved with the button still down.
    pub(crate) fn pick_to(&mut self, x: i32, y: i32) {
        let Some(from) = self.picking else { return };
        let to = self.grid.near(x, y);
        self.write_range(from, to);
    }

    fn write_range(&mut self, from: CellRef, to: CellRef) {
        let range = RangeRef::new(from, to);
        let Some(field) = self.range_field() else { return };
        field.set(if from == to { from.a1() } else { range.a1() });
        self.picked = Some(range);
        self.touched = true;
        let r = self.form.as_ref().map_or_else(R::default, form::Form::extent);
        self.mark(r);
    }
}

#[cfg(test)]
mod tests {
    use super::matching;

    #[test]
    fn names_are_offered_by_their_start_until_one_is_whole() {
        let all = ["SUM", "SUMIF", "VLOOKUP"].map(String::from);
        assert_eq!(matching(&all, "su"), ["SUM", "SUMIF"]);
        assert_eq!(matching(&all, "sum"), ["SUM", "SUMIF"], "a longer name can still be meant");
        assert!(matching(&all, "vlookup").is_empty() && matching(&all, "x").is_empty());
    }
}
