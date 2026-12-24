//! Where rows and columns are on the screen: headings, frozen panes, scrolling and hit testing.
use gridcraft_core::{CellRef, MAX_COLS, MAX_ROWS, RangeRef};
use gridcraft_model::{Anchor, LineIndex, Sheet};

use crate::canvas::R;
use crate::fonts::{UI, fonts};

/// Reach of the pointer around a heading's edge, in pixels.
const EDGE: i32 = 3;
const HEAD_H: i32 = 18;

/// A row or column on the screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Line {
    pub i: u32,
    pub at: i32,
    pub size: i32,
}

/// Rows or columns: their sizes, what is frozen and how far they are scrolled.
#[derive(Default)]
pub(crate) struct Axis {
    index: LineIndex,
    zoom: f64,
    max: u32,
    pub freeze: u32,
    /// First line shown after the frozen ones.
    pub first: u32,
    pub lines: Vec<Line>,
    /// Screen positions where the cells, and the scrolled part of them, begin and end.
    pub start: i32,
    pub split: i32,
    pub end: i32,
}

impl Axis {
    fn px(&self, line: u32) -> i32 {
        (self.index.start(line) * self.zoom).round() as i32
    }

    fn fit(&mut self, index: LineIndex, zoom: f64, freeze: u32, span: (i32, i32)) {
        (self.index, self.zoom, self.freeze, self.start, self.end) = (index, zoom, freeze, span.0, span.1);
        self.first = self.first.max(freeze).min(self.max - 1);
        self.first = self.index.next_visible(self.first).unwrap_or(self.first);
        self.lines.clear();
        self.split = span.0;
        if freeze > 0 {
            self.push(0, freeze - 1, span.0);
            self.split = span.0 + self.px(freeze);
        }
        self.push(self.first, self.max - 1, self.split);
    }

    fn push(&mut self, from: u32, to: u32, at: i32) {
        let base = self.px(from);
        let lines = self.index.visible(from, to).map(|i| Line { i, at: at + self.px(i) - base, size: self.px(i + 1) - self.px(i) });
        let end = self.end;
        let shown: Vec<Line> = lines.take_while(|l| l.at < end).collect();
        self.lines.extend(shown.into_iter().filter(|l| l.size > 0));
    }

    /// Where a line starts, on the screen or beyond it.
    pub fn at(&self, line: u32) -> i32 {
        if line < self.freeze { self.start + self.px(line) } else { self.split + self.px(line) - self.px(self.first) }
    }

    pub fn size(&self, line: u32) -> i32 {
        self.px(line + 1) - self.px(line)
    }

    /// Lines `from..=to` as a start and an end. A frozen edge hides what is scrolled under it.
    fn span(&self, from: u32, to: u32) -> (i32, i32) {
        let start = if from >= self.freeze { self.at(from) } else { self.start + self.px(from) };
        let end = if to < self.freeze { self.at(to) + self.size(to) } else { (self.at(to) + self.size(to)).max(self.split) };
        (if from < self.freeze { start } else { start.max(self.split) }, end)
    }

    fn hit(&self, pos: i32) -> Option<Line> {
        self.lines.iter().copied().find(|l| pos >= l.at && pos < l.at + l.size)
    }

    /// The line under `pos`, or the nearest shown one.
    fn near(&self, pos: i32) -> u32 {
        self.hit(pos).or(if pos < self.start { self.lines.first() } else { self.lines.last() }.copied()).map_or(self.first, |l| l.i)
    }

    /// Scroll to show the whole of `line`.
    fn reveal(&mut self, line: u32) -> bool {
        let old = self.first;
        if line < self.freeze {
            return false;
        }
        if line < self.first {
            self.first = line;
        } else if self.at(line) + self.size(line) > self.end {
            let start = self.index.start(line + 1) - f64::from(self.end - self.split) / self.zoom;
            self.first = (self.index.at(start.max(0.0)) + 1).min(line).max(self.freeze);
        }
        self.first != old
    }

    /// Lines wholly shown in the scrolled part, at least one.
    pub fn page(&self) -> u32 {
        self.lines.iter().filter(|l| l.i >= self.first && l.at + l.size <= self.end).count().max(1) as u32
    }

    pub fn scroll(&mut self, by: i64) -> bool {
        let old = self.first;
        let mut to = (i64::from(old) + by).clamp(i64::from(self.freeze), i64::from(self.max) - 1) as u32;
        if by < 0 {
            // Step over hidden lines, which would otherwise swallow the scroll.
            while to > self.freeze && self.size(to) == 0 {
                to -= 1;
            }
        }
        self.first = self.index.next_visible(to).unwrap_or(to);
        self.first != old
    }
}

/// What is under the pointer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Hit {
    Corner,
    Col(u32),
    Row(u32),
    ColEdge(u32),
    RowEdge(u32),
    Cell(CellRef),
}

pub(crate) struct Grid {
    pub area: R,
    pub rows: Axis,
    pub cols: Axis,
    pub zoom: f64,
}

impl Grid {
    pub fn new() -> Self {
        let axis = |max| Axis { max, zoom: 1.0, ..Axis::default() };
        Self { area: R::default(), rows: axis(MAX_ROWS), cols: axis(MAX_COLS), zoom: 1.0 }
    }

    /// Lay out `sh` in `area` from the scroll position it has.
    pub fn fit(&mut self, sh: &Sheet, area: R) {
        self.area = area;
        self.zoom = f64::from(sh.zoom.clamp(10, 400)) / 100.0;
        let (rows, cols) = sh.freeze.unwrap_or((0, 0));
        let index = LineIndex::new(&sh.rows, sh.default_row_height, MAX_ROWS);
        let top = area.y + if sh.show_headings { HEAD_H } else { 0 };
        self.rows.fit(index, self.zoom, rows, (top, area.bottom()));
        let last = self.rows.lines.last().map_or(1, |l| l.i + 1);
        let head = if sh.show_headings { fonts().width(UI, &last.to_string()).max(20) + 12 } else { 0 };
        let index = LineIndex::new(&sh.cols, sh.default_col_width, MAX_COLS);
        self.cols.fit(index, self.zoom, cols, (area.x + head, area.right()));
    }

    /// The part of the window that shows cells.
    pub fn cells(&self) -> R {
        R::new(self.cols.start, self.rows.start, self.cols.end - self.cols.start, self.rows.end - self.rows.start)
    }

    /// The four panes. Without frozen rows and columns only the last has a size.
    pub fn panes(&self) -> [(bool, bool, R); 4] {
        let (x, y) = (&self.cols, &self.rows);
        let part = |a: &Axis, frozen: bool| if frozen { (a.start, a.split.min(a.end)) } else { (a.split.min(a.end), a.end) };
        [(true, true), (true, false), (false, true), (false, false)].map(|(fr, fc)| {
            let ((x0, x1), (y0, y1)) = (part(x, fc), part(y, fr));
            (fr, fc, R::new(x0, y0, x1 - x0, y1 - y0))
        })
    }

    /// The place of a range, cut off at the edges of the panes it starts and ends in.
    pub fn place(&self, r: RangeRef) -> R {
        let (x0, x1) = self.cols.span(r.start.col, r.end.col);
        let (y0, y1) = self.rows.span(r.start.row, r.end.row);
        // Far away edges would overflow later sums.
        let near = |v: i32| v.clamp(-20_000, 20_000);
        R::new(near(x0), near(y0), near(x1) - near(x0), near(y1) - near(y0))
    }

    /// The whole of a range as if nothing hid it, to centre text in a merged cell.
    pub fn whole(&self, r: RangeRef) -> R {
        let (x, y) = (self.cols.at(r.start.col), self.rows.at(r.start.row));
        R::new(x, y, self.cols.at(r.end.col) + self.cols.size(r.end.col) - x, self.rows.at(r.end.row) + self.rows.size(r.end.row) - y)
    }

    pub fn cell(&self, c: CellRef) -> R {
        R::new(self.cols.at(c.col), self.rows.at(c.row), self.cols.size(c.col), self.rows.size(c.row))
    }

    pub fn object(&self, a: &Anchor) -> R {
        let px = |v: f32| (f64::from(v) * self.zoom).round() as i32;
        R::new(self.cols.at(a.cell.col) + px(a.dx), self.rows.at(a.cell.row) + px(a.dy), px(a.width).max(1), px(a.height).max(1))
    }

    pub fn hit(&self, x: i32, y: i32) -> Option<Hit> {
        if !self.area.has(x, y) {
            return None;
        }
        let (top, left) = (y < self.rows.start, x < self.cols.start);
        let edge = |a: &Axis, pos: i32| a.lines.iter().rev().find(|l| (pos - l.at - l.size).abs() <= EDGE && l.size > 2 * EDGE).map(|l| l.i);
        Some(match (top, left) {
            (true, true) => Hit::Corner,
            (true, false) => edge(&self.cols, x).map_or_else(|| Hit::Col(self.cols.near(x)), Hit::ColEdge),
            (false, true) => edge(&self.rows, y).map_or_else(|| Hit::Row(self.rows.near(y)), Hit::RowEdge),
            (false, false) => Hit::Cell(self.near(x, y)),
        })
    }

    /// The cell at a point, or the nearest shown one.
    pub fn near(&self, x: i32, y: i32) -> CellRef {
        CellRef::new(self.rows.near(y), self.cols.near(x))
    }

    /// Scroll until the cell shows. The caller lays out the sheet again when something moved.
    pub fn reveal(&mut self, c: CellRef) -> bool {
        let (rows, cols) = (self.rows.reveal(c.row), self.cols.reveal(c.col));
        rows || cols
    }
}

#[cfg(test)]
mod tests {
    use super::{Grid, Hit};
    use crate::canvas::R;
    use gridcraft_core::{CellRef, RangeRef};
    use gridcraft_model::{LineInfo, Sheet};

    const AREA: R = R { x: 0, y: 100, w: 700, h: 400 };

    #[test]
    fn scrolling_shows_the_cell_and_keeps_frozen_lines() {
        let mut sh = Sheet::new("S");
        sh.freeze = Some((2, 1));
        let mut g = Grid::new();
        g.fit(&sh, AREA);
        let far = CellRef::new(500, 60);
        assert!(g.reveal(far));
        g.fit(&sh, AREA);
        let r = g.cell(far);
        assert!(g.cells().cut(r) == r, "{r:?} is not wholly in {:?}", g.cells());
        assert!(!g.reveal(far), "a cell in view needs no scrolling");
        assert_eq!(g.rows.lines[1].i, 1);
        assert!(g.rows.lines[2].i > 2 && g.cols.lines[1].i > 1);
        assert_eq!(g.hit(r.x + r.w / 2, r.y + r.h / 2), Some(Hit::Cell(far)));
        // A range that begins in the frozen rows and ends in the scrolled ones covers both.
        let across = g.place(RangeRef::new(CellRef::new(0, 0), far));
        assert_eq!((across.x, across.y), (g.cols.start, g.rows.start));
        assert_eq!((across.right(), across.bottom()), (r.right(), r.bottom()));
    }

    #[test]
    fn hidden_lines_take_no_room() {
        let mut sh = Sheet::new("S");
        for row in 3..40 {
            sh.rows.insert(row, LineInfo { hidden: true, ..LineInfo::default() });
        }
        let mut g = Grid::new();
        g.fit(&sh, AREA);
        assert_eq!(g.rows.lines[3].i, 40);
        assert_eq!(g.rows.lines[2].at + g.rows.lines[2].size, g.rows.lines[3].at);
        for _ in 0..4 {
            g.rows.scroll(1);
        }
        assert_eq!(g.rows.first, 41);
        g.rows.scroll(-2);
        assert_eq!(g.rows.first, 2);
    }
}
