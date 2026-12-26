//! Looking into formulas: the arrows between cells, and where the printed pages end.
use gridcraft_core::{CellRef, RangeRef};
use serde_json::{Value as Json, json};

use crate::app::App;
use crate::canvas::{Canvas, INK, R};
use crate::grid::Grid;
use crate::lang::{fill, tr};

const BLUE: u32 = 0x1f4fd8;
const RED: u32 = 0xd01010;
/// Most cells one step of tracing starts from.
const STEP: usize = 200;
/// Arrows' ends are kept this close to the window.
const NEAR: i32 = 6000;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Arrow {
    pub from: RangeRef,
    pub to: CellRef,
    pub error: bool,
}

/// The arrows on one sheet. They go when the sheet or the workbook changes.
#[derive(Default)]
pub(crate) struct Traces {
    /// Workbook, sheet and revision they were traced in.
    key: ((u64, u64), u64),
    /// The cell tracing began at.
    start: CellRef,
    pub arrows: Vec<Arrow>,
    /// Cells the next step back, and forward, starts from.
    before: Vec<CellRef>,
    after: Vec<CellRef>,
}

impl Traces {
    fn add(&mut self, a: Arrow) {
        if !self.arrows.contains(&a) {
            self.arrows.push(a);
        }
    }

    pub fn of(&self, key: ((u64, u64), u64)) -> &[Arrow] {
        if self.key == key { &self.arrows } else { &[] }
    }
}

/// Where page ends show on a sheet: the rows and columns a page starts at.
#[derive(Default)]
pub(crate) struct Pages {
    key: ((u64, u64), u64),
    pub rows: Vec<u32>,
    pub cols: Vec<u32>,
}

impl App {
    fn trace_key(&self) -> ((u64, u64), u64) {
        (self.shown.sheet, self.s.active().map_or(0, |d| d.revision))
    }

    fn query(&mut self, id: &str, params: Json) -> Option<Json> {
        match self.s.execute(id, params) {
            Ok(v) => Some(v),
            Err(e) => {
                self.say(&crate::app::told(&e));
                None
            }
        }
    }

    /// One more step back to what the cell reads, or forward to what reads it.
    pub(crate) fn trace(&mut self, back: bool) {
        let Some((at, sheet)) = self.s.active().and_then(|d| Some((d.selection.active, d.wb.sheet(d.sheet_index())?.name.clone()))) else {
            return;
        };
        let key = self.trace_key();
        if self.traces.key != key || self.traces.start != at {
            let kept = if self.traces.key == key { std::mem::take(&mut self.traces.arrows) } else { Vec::new() };
            self.traces = Traces { key, start: at, arrows: kept, before: vec![at], after: vec![at] };
        }
        let cells = if back { self.traces.before.clone() } else { self.traces.after.clone() };
        let (mut next, mut elsewhere, had) = (Vec::new(), Vec::new(), self.traces.arrows.len());
        for cell in cells.into_iter().take(STEP) {
            let id = if back { "formulas.tracePrecedents" } else { "formulas.traceDependents" };
            let Some(found) = self.query(id, json!({"cell": cell.a1()})) else { return };
            for one in found.as_array().into_iter().flatten() {
                let text = one[if back { "range" } else { "cell" }].as_str().unwrap_or_default();
                let Some(range) = RangeRef::parse(text) else { continue };
                if one["sheet"].as_str() != Some(sheet.as_str()) {
                    elsewhere.push(format!("{}!{text}", one["sheet"].as_str().unwrap_or_default()));
                    continue;
                }
                let arrow = if back {
                    Arrow { from: range, to: cell, error: false }
                } else {
                    Arrow { from: RangeRef::cell(cell), to: range.start, error: false }
                };
                self.traces.add(arrow);
                // Follow each cell of a small range further; a large one by its first cell.
                if range.count() <= STEP as u64 {
                    next.extend(range.iter());
                } else {
                    next.push(range.start);
                }
            }
        }
        next.sort_unstable();
        next.dedup();
        if back {
            self.traces.before = next;
        } else {
            self.traces.after = next;
        }
        if let Some(first) = elsewhere.first() {
            self.notice = fill(tr("Also on another sheet: {0}"), &[first]);
        } else if had == self.traces.arrows.len() {
            self.say("There is nothing more to trace");
        }
        self.arrange();
    }

    pub(crate) fn trace_error(&mut self) {
        let Some(d) = self.s.active() else { return };
        let (at, sheet) = (d.selection.active, d.wb.sheet(d.sheet_index()).map(|s| s.name.clone()).unwrap_or_default());
        let Some(found) = self.query("formulas.traceError", json!({"cell": at.a1()})) else { return };
        if found["error"].is_null() {
            return self.say("The active cell has no error");
        }
        self.traces = Traces { key: self.trace_key(), start: at, ..Traces::default() };
        for arrow in found["arrows"].as_array().into_iter().flatten() {
            let (from, to) = (&arrow["from"], &arrow["to"]);
            if from["sheet"].as_str() != Some(sheet.as_str()) || to["sheet"].as_str() != Some(sheet.as_str()) {
                continue;
            }
            let range = from["range"].as_str().and_then(RangeRef::parse);
            let cell = to["cell"].as_str().and_then(CellRef::parse);
            if let Some((from, to)) = range.zip(cell) {
                self.traces.add(Arrow { from, to, error: arrow["kind"] == "error" });
            }
        }
        if let Some(source) = found["source"]["cell"].as_str() {
            self.notice = fill(tr("The error starts in {0}"), &[&format!("{}!{source}", found["source"]["sheet"].as_str().unwrap_or_default())]);
        }
        self.arrange();
    }

    pub(crate) fn remove_arrows(&mut self) {
        self.traces = Traces::default();
        self.arrange();
    }

    /// Work out again where the pages end, if they show and something changed.
    pub(crate) fn find_pages(&mut self) {
        if !self.breaks {
            return;
        }
        let key = self.trace_key();
        if self.pages.key == key {
            return;
        }
        let found = self.s.execute("file.printPreview", json!({"sheets": "active"})).unwrap_or(Json::Null);
        let (mut rows, mut cols) = (Vec::new(), Vec::new());
        for page in found["pageList"].as_array().into_iter().flatten() {
            let Some(r) = page["range"].as_str().and_then(RangeRef::parse) else { continue };
            rows.extend([r.start.row, r.end.row + 1]);
            cols.extend([r.start.col, r.end.col + 1]);
        }
        for list in [&mut rows, &mut cols] {
            list.sort_unstable();
            list.dedup();
        }
        self.pages = Pages { key, rows, cols };
    }
}

fn line(c: &mut Canvas, (x0, y0): (i32, i32), (x1, y1): (i32, i32), ink: u32) {
    let steps = (x1 - x0).abs().max((y1 - y0).abs()).max(1);
    for i in 0..=steps {
        let (x, y) = (x0 + (x1 - x0) * i / steps, y0 + (y1 - y0) * i / steps);
        c.dot(x, y, ink, 255);
    }
}

/// Each arrow from its first cell to the one that reads it; a range is boxed.
pub(crate) fn draw_arrows(c: &mut Canvas, g: &Grid, arrows: &[Arrow]) {
    let middle = |cell: CellRef| {
        let r = g.cell(cell);
        ((r.x + r.w / 2).clamp(-NEAR, NEAR), (r.y + r.h / 2).clamp(-NEAR, NEAR))
    };
    for a in arrows {
        let ink = if a.error { RED } else { BLUE };
        if !a.from.is_single() {
            c.frame(g.place(a.from), 1, ink);
        }
        let (from, to) = (middle(a.from.start), middle(a.to));
        line(c, from, to, ink);
        c.fill(R::new(from.0 - 2, from.1 - 2, 5, 5), ink);
        // The head: two short strokes back along the line.
        let (dx, dy) = (f64::from(from.0 - to.0), f64::from(from.1 - to.1));
        let long = dx.hypot(dy);
        if long < 1.0 {
            continue;
        }
        for turn in [0.4_f64, -0.4] {
            let (sin, cos) = turn.sin_cos();
            let end = (to.0 + ((dx * cos - dy * sin) * 9.0 / long).round() as i32, to.1 + ((dx * sin + dy * cos) * 9.0 / long).round() as i32);
            line(c, to, end, ink);
        }
    }
}

/// Dashed lines where one printed page ends and the next begins.
pub(crate) fn draw_pages(c: &mut Canvas, g: &Grid, pages: &Pages) {
    let cells = g.cells();
    for row in &pages.rows {
        let y = g.rows.at(*row) - 1;
        if y >= cells.y && y < cells.bottom() {
            c.dashed(R::new(cells.x, y, cells.w, 1), INK);
        }
    }
    for col in &pages.cols {
        let x = g.cols.at(*col) - 1;
        if x >= cells.x && x < cells.right() {
            c.dashed(R::new(x, cells.y, 1, cells.h), INK);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Arrow, draw_arrows};
    use crate::canvas::{Canvas, R};
    use crate::grid::Grid;
    use gridcraft_core::{CellRef, RangeRef};
    use gridcraft_model::Sheet;

    #[test]
    fn an_arrow_joins_its_cells_even_from_far_off_the_window() {
        let mut g = Grid::new();
        g.fit(&Sheet::new("S"), R::new(0, 0, 400, 300));
        let mut c = Canvas::new(400, 300);
        let to = CellRef::new(5, 2);
        let blank = c.px.clone();
        draw_arrows(&mut c, &g, &[Arrow { from: RangeRef::cell(CellRef::new(900_000, 2)), to, error: false }]);
        let r = g.cell(to);
        let at = |x: i32, y: i32| ((y * c.w) + x) as usize;
        assert_ne!(c.px[at(r.x + r.w / 2, r.y + r.h - 1)], blank[at(r.x + r.w / 2, r.y + r.h - 1)]);
    }
}
