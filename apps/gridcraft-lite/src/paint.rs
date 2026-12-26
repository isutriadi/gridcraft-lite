//! Cells on the canvas: fills, text, borders, conditional formats and marks.
use std::collections::HashSet;

use gridcraft_core::{CellRef, RangeRef, Value};
use gridcraft_engine::cf::{CfCache, CfLook, icon_count};
use gridcraft_engine::{Selection, display, regional, tables};
use gridcraft_model::{BorderLine, BorderStyle, Color, HAlign, PatternType, Sheet, Style, Underline, VAlign, VertAlign, Workbook};

use crate::audit::{Arrow, draw_arrows};
use crate::canvas::{Canvas, FACE, INK, LIGHT, R, SHADE};
use crate::fonts::{Type, UI, UI_BOLD, fonts};
use crate::grid::Grid;

const PAPER: u32 = 0xffffff;
const LINE: u32 = 0xc0c0c0;
const TINT: u32 = 0xa8bcdc;
const PAD: i32 = 2;
/// Hidden columns searched for text that runs into view from the left.
const REACH: u32 = 40;
pub(crate) const FILTER: i32 = 15;
/// Outlines of the ranges a formula being typed refers to.
pub(crate) const REFS: [u32; 4] = [0x0000ff, 0x008000, 0x9900cc, 0x800000];

/// Everything the cells need to be drawn.
pub(crate) struct Scene<'a> {
    pub wb: &'a Workbook,
    pub si: usize,
    pub sh: &'a Sheet,
    pub sel: &'a Selection,
    /// Copied ranges, boxed in dashes.
    pub copied: Vec<RangeRef>,
    pub refs: Vec<(RangeRef, u32)>,
    /// The mouse is over a place that a drag would fill or move to.
    pub target: Option<RangeRef>,
    /// Traced arrows.
    pub arrows: &'a [Arrow],
}

struct Cell {
    at: CellRef,
    r: R,
    style: Style,
    fill: Option<u32>,
    cf: Option<CfLook>,
    last: CellRef,
    /// Outside the window: only its text can show.
    away: bool,
}

struct Text {
    lines: Vec<String>,
    face: Type,
    ink: u32,
    h: HAlign,
    /// Text may run over blank neighbours.
    loose: bool,
}

pub(crate) fn rgb([r, g, b]: [u8; 3]) -> u32 {
    u32::from(r) << 16 | u32::from(g) << 8 | u32::from(b)
}

pub(crate) fn color(wb: &Workbook, c: Color, auto: u32) -> u32 {
    c.resolve(&wb.theme).map_or(auto, rgb)
}

/// The face a workbook font has on the screen. Its size is in points.
pub(crate) fn face(font: &gridcraft_model::Font, zoom: f64) -> Type {
    let px = f64::from(font.size) * 96.0 / 72.0 * zoom;
    Type::new(&font.name, px as f32, font.bold, font.italic)
}

fn blank(sh: &Sheet, c: CellRef) -> bool {
    sh.value_ref(c).is_none_or(|v| matches!(v, Value::Empty))
}

/// The cell's own style with its table's and conditional formats over it.
fn look(s: &Scene, c: CellRef, cache: &mut CfCache) -> (Style, Option<u32>, Option<CfLook>) {
    let mut style = match s.sh.table_at(c) {
        Some(t) => tables::table_cell_shown_style(s.wb, s.si, t, cache.table_edges(s.sh, t), c),
        None => s.wb.styles.get(s.sh.style_id(c)).clone(),
    };
    let cf = cache.look(s.wb, s.si, c);
    if let Some(over) = cf.as_ref().and_then(|l| l.style.as_ref()) {
        overlay(&mut style, over);
    }
    let part = |c: Color, auto: u32| color(s.wb, c, auto);
    let mut fill = match style.fill.pattern {
        PatternType::None => None,
        PatternType::Solid => style.fill.fg.resolve(&s.wb.theme).map(rgb),
        // Hatching shows as the shade it has from a distance.
        _ => {
            let (fg, bg) = (part(style.fill.fg, 0), part(style.fill.bg, PAPER));
            Some(((fg >> 2) & 0x3f3f3f) + 3 * ((bg >> 2) & 0x3f3f3f))
        }
    };
    if let Some(scale) = cf.as_ref().and_then(|l| l.scale_fill) {
        fill = Some(rgb(scale));
    }
    (style, fill, cf)
}

fn overlay(style: &mut Style, over: &Style) {
    if over.fill.pattern != PatternType::None {
        style.fill = over.fill;
    }
    if over.font.color != Color::Auto {
        style.font.color = over.font.color;
    }
    style.font.bold |= over.font.bold;
    style.font.italic |= over.font.italic;
    style.font.strike |= over.font.strike;
    if over.font.underline != Underline::None {
        style.font.underline = over.font.underline;
    }
    if over.num_fmt.as_str() != "General" {
        style.num_fmt = over.num_fmt.clone();
    }
    let (to, from) = (&mut style.borders, &over.borders);
    for (to, from) in [(&mut to.left, from.left), (&mut to.right, from.right), (&mut to.top, from.top), (&mut to.bottom, from.bottom)] {
        if !from.is_none() {
            *to = from;
        }
    }
}

impl Grid {
    /// Draw the headings, cells, selection and marks that touch the canvas's clip.
    pub fn draw(&self, c: &mut Canvas, s: &Scene, handle: bool) {
        let whole = c.clip(c.bounds());
        c.clip(whole);
        let mut cache = CfCache::new();
        for (fr, fc, pane) in self.panes() {
            let part = pane.cut(whole);
            if !part.empty() {
                c.clip(part);
                self.pane(c, s, (fr, fc), &mut cache);
                self.marks(c, s, handle);
            }
        }
        c.clip(self.cells().cut(whole));
        draw_arrows(c, self, s.arrows);
        // The edge of the frozen part.
        if self.cols.freeze > 0 {
            c.fill(R::new(self.cols.split - 1, self.rows.start, 1, self.area.h), INK);
        }
        if self.rows.freeze > 0 {
            c.fill(R::new(self.cols.start, self.rows.split - 1, self.area.w, 1), INK);
        }
        c.clip(self.area.cut(whole));
        self.headings(c, s.sel);
        c.clip(whole);
    }

    fn headings(&self, c: &mut Canvas, sel: &Selection) {
        let (left, top) = (self.cols.start - self.area.x, self.rows.start - self.area.y);
        if left == 0 {
            return;
        }
        let button = |c: &mut Canvas, r: R, label: &str, chosen: (bool, bool)| {
            c.fill(r, if chosen.1 { SHADE } else { FACE });
            c.edge(r, LIGHT, SHADE);
            let (ink, face) = (if chosen.1 { LIGHT } else { INK }, if chosen.0 { UI_BOLD } else { UI });
            let w = fonts().width(face, label);
            c.write((r.x + (r.w - w) / 2, r.y + r.h / 2 + 4), label, face, ink);
        };
        button(c, R::new(self.area.x, self.area.y, left, top), "", (false, false));
        let old = c.clip(c.clipped(R::new(self.cols.start, self.area.y, self.area.w, top)));
        for l in &self.cols.lines {
            let on = |r: &&RangeRef| l.i >= r.start.col && l.i <= r.end.col;
            let hit = sel.ranges.iter().find(on);
            let r = R::new(l.at, self.area.y, l.size, top);
            button(
                c,
                r,
                &gridcraft_core::col_to_letters(l.i),
                (hit.is_some(), hit.is_some_and(|r| r.count() >= u64::from(gridcraft_core::MAX_ROWS))),
            );
        }
        c.clip(old);
        c.clip(c.clipped(R::new(self.area.x, self.rows.start, left, self.area.h)));
        for l in &self.rows.lines {
            let hit = sel.ranges.iter().find(|r| l.i >= r.start.row && l.i <= r.end.row);
            let r = R::new(self.area.x, l.at, left, l.size);
            let all = hit.is_some_and(|r| r.start.col == 0 && r.end.col == gridcraft_core::MAX_COLS - 1);
            button(c, r, &(l.i + 1).to_string(), (hit.is_some(), all));
        }
        c.clip(old);
    }

    fn pane(&self, c: &mut Canvas, s: &Scene, frozen: (bool, bool), cache: &mut CfCache) {
        let clip = c.clipped(c.bounds());
        c.fill(clip, PAPER);
        let rows: Vec<_> =
            self.rows.lines.iter().filter(|l| (l.i < self.rows.freeze) == frozen.0 && l.at <= clip.bottom() && l.at + l.size >= clip.y).collect();
        let cols: Vec<_> = self.cols.lines.iter().filter(|l| (l.i < self.cols.freeze) == frozen.1).collect();
        if s.sh.show_gridlines {
            for l in &rows {
                c.fill(R::new(clip.x, l.at + l.size - 1, clip.w, 1), LINE);
            }
            for l in &cols {
                c.fill(R::new(l.at + l.size - 1, clip.y, 1, clip.h), LINE);
            }
        }
        let (Some(first), Some(last), Some(top), Some(bottom)) = (cols.first(), cols.last(), rows.first(), rows.last()) else { return };
        let shown = RangeRef::new(CellRef::new(top.i, first.i), CellRef::new(bottom.i, last.i));
        let merges: Vec<RangeRef> = s.sh.merges.iter().copied().filter(|m| m.intersects(&shown)).collect();
        let mut cells = Vec::with_capacity(rows.len() * cols.len());
        let mut add = |at: CellRef, r: R, last: CellRef, away: bool| {
            let (style, fill, cf) = look(s, at, cache);
            cells.push(Cell { at, r, style, fill, cf, last, away });
        };
        for row in &rows {
            // Text may come in from columns scrolled out of view.
            let from = first.i;
            let away = (from.saturating_sub(REACH)..from).rev().map(|col| CellRef::new(row.i, col)).find(|a| !blank(s.sh, *a));
            if let Some(a) = away.filter(|a| merges.iter().all(|m| !m.contains(*a))) {
                add(a, self.cell(a), a, true);
            }
            for col in &cols {
                let at = CellRef::new(row.i, col.i);
                if merges.iter().all(|m| !m.contains(at)) {
                    add(at, R::new(col.at, row.at, col.size, row.size), at, false);
                }
            }
        }
        for m in &merges {
            add(m.start, self.whole(*m), m.end, false);
        }
        let plain = !s.sh.show_gridlines;
        for cell in &cells {
            let r = cell.r;
            if let Some(fill) = cell.fill.or_else(|| (cell.at != cell.last).then_some(PAPER)).filter(|_| !cell.away) {
                let own = cell.fill.is_none() && !plain;
                c.fill(if own { R::new(r.x, r.y, r.w - 1, r.h - 1) } else { R::new(r.x - 1, r.y - 1, r.w + 1, r.h + 1) }, fill);
            }
            self.conditional(c, cell);
        }
        let filled: HashSet<CellRef> = cells.iter().filter(|x| x.fill.is_some()).map(|x| x.at).collect();
        for cell in &cells {
            self.text(c, s, cell, &filled);
        }
        for cell in cells.iter().filter(|x| !x.away) {
            self.borders(c, s, cell);
            self.flags(c, s, cell);
        }
    }

    /// Data bars and icons.
    fn conditional(&self, c: &mut Canvas, cell: &Cell) {
        let Some(cf) = &cell.cf else { return };
        let r = cell.r;
        if let Some((part, bar, _)) = cf.bar {
            let w = ((r.w - 4) as f32 * part.clamp(0.0, 1.0)) as i32;
            c.fill(R::new(r.x + 1, r.y + 1, w, r.h - 3), rgb(bar));
        }
        if let Some((set, i)) = &cf.icon {
            let n = icon_count(set).max(2);
            let ink = match i * 3 / n {
                0 => 0xd13b2f,
                1 => 0xe0a020,
                _ => 0x2e9e4f,
            };
            let at = (r.x + 8, r.y + r.h / 2);
            if set.to_ascii_lowercase().contains("arrow") {
                let dir = if *i == 0 {
                    1
                } else if i + 1 == n {
                    -1
                } else {
                    2
                };
                c.arrow(at.0, at.1, dir, ink);
                c.arrow(at.0 + i32::from(dir == 2), at.1 + i32::from(dir != 2), dir, ink);
            } else {
                for d in -4..=4_i32 {
                    let half = [4, 4, 4, 3, 2][d.unsigned_abs() as usize];
                    c.fill(R::new(at.0 - half, at.1 + d, 2 * half + 1, 1), ink);
                }
            }
        }
    }

    fn prepare(&self, s: &Scene, cell: &Cell) -> Option<Text> {
        if cell.cf.as_ref().is_some_and(|l| l.hide_value) {
            return None;
        }
        let v = s.sh.value(cell.at);
        let formula = if s.sh.show_formulas { s.sh.cell(cell.at).and_then(|x| x.formula.as_ref()).map(|f| format!("={}", f.text)) } else { None };
        if matches!(v, Value::Empty) && formula.is_none() {
            return None;
        }
        if formula.is_none() && !s.sh.show_zeros && v.as_f64() == Some(0.0) {
            return None;
        }
        let st = &cell.style;
        let mut face = face(&st.font, self.zoom);
        if st.font.vert != VertAlign::Baseline {
            face = face.resized(face.px() * 2 / 3);
        }
        let room = cell.r.w - 2 * PAD - 1;
        let mut ink = color(s.wb, st.font.color, INK);
        let digit = fonts().width(face, "0").max(1);
        let code = st.num_fmt.as_str();
        let mut fill = None;
        let (mut text, numeric) = match (formula, &v) {
            (Some(f), _) => (f, false),
            // The General format shortens a number to its column.
            (_, Value::Number(n)) if code == "General" && matches!(st.align.h, HAlign::General | HAlign::Left | HAlign::Right | HAlign::Center) => {
                let chars = (room / digit).clamp(1, 11) as usize;
                (regional::general_fit(*n, chars, s.wb).unwrap_or_else(|| "#".repeat(chars)), true)
            }
            _ => {
                let f = display::format(&v, code, s.wb);
                if let Some(c) = f.color.and_then(|c| c.rgb()) {
                    ink = rgb(c);
                }
                fill = f.fill;
                (f.text, f.numeric)
            }
        };
        let turned = st.align.rotation != 0;
        if let Some((c, at)) = fill
            && let (Some(head), Some(tail)) = (text.get(..at), text.get(at..))
        {
            let w = fonts().glyph(face, c).advance.max(1);
            let n = (room - fonts().width(face, &text)).max(0) / w;
            text = format!("{head}{}{tail}", c.to_string().repeat(n.min(2000) as usize));
        }
        if numeric && !turned && fonts().width(face, &text) > room {
            text = "#".repeat((room / fonts().width(face, "#").max(1)).max(1) as usize);
        }
        let h = match (st.align.h, &v) {
            (HAlign::General, Value::Bool(_) | Value::Error(_)) => HAlign::Center,
            (HAlign::General, _) if numeric => HAlign::Right,
            (HAlign::General, _) => HAlign::Left,
            (h, _) => h,
        };
        if h == HAlign::Fill {
            let w = fonts().width(face, &text).max(1);
            text = text.repeat((room / w).clamp(1, 200) as usize);
        }
        if st.align.shrink && !st.align.wrap {
            let w = fonts().width(face, &text);
            if w > room {
                face = face.resized(face.px() * room.max(1) / w);
            }
        }
        let wraps = (st.align.wrap || matches!(h, HAlign::Justify | HAlign::Distributed)) && !numeric;
        let lines = if wraps { wrap(&text, face, room) } else { vec![text.replace('\n', " ")] };
        let loose = !wraps && !numeric && cell.at == cell.last && !matches!(h, HAlign::Fill) && !st.align.shrink;
        Some(Text { lines, face, ink, h, loose })
    }

    fn text(&self, c: &mut Canvas, s: &Scene, cell: &Cell, filled: &HashSet<CellRef>) {
        let Some(t) = self.prepare(s, cell) else { return };
        let r = cell.r;
        if matches!(cell.style.align.rotation, -90..=-1 | 1..=90) {
            return turned(c, cell, &t);
        }
        if cell.style.align.rotation != 0 {
            return stacked(c, cell, &t);
        }
        let (ascent, descent) = fonts().line(t.face);
        let height = ascent + descent;
        let tall = height * t.lines.len() as i32;
        let indent = i32::from(cell.style.align.indent) * (9.0 * self.zoom) as i32;
        let icon = if cell.cf.as_ref().is_some_and(|l| l.icon.is_some()) { 16 } else { 0 };
        let mut y = match cell.style.align.v {
            VAlign::Top => r.y,
            VAlign::Bottom => r.bottom() - 1 - tall,
            _ => r.y + (r.h - 1 - tall) / 2,
        };
        // The first lines matter most when a row is too low for all.
        if t.lines.len() > 1 {
            y = y.max(r.y);
        }
        for line in &t.lines {
            let w = fonts().width(t.face, line);
            let end = if t.h == HAlign::CenterAcross { self.across(s, cell) } else { r.right() };
            let x = match t.h {
                HAlign::Right => r.right() - 1 - PAD - indent - w,
                HAlign::Center | HAlign::CenterAcross => r.x + (end - r.x - w) / 2,
                _ => r.x + PAD + indent + icon,
            };
            let mut room = R::new(r.x, r.y, end.max(r.right()) - r.x - 1, r.h - 1);
            if t.loose && (x < room.x || x + w > room.right()) {
                room = self.spread(s, cell, (x, x + w));
                self.join(c, cell, room, filled);
            }
            let old = c.clip(c.clipped(room));
            let base = y + ascent - if cell.style.font.vert == VertAlign::Superscript { ascent / 2 } else { 0 };
            c.write((x, base), line, t.face, t.ink);
            rules(c, &cell.style, R::new(x, base, w, ascent), t.ink);
            c.clip(old);
            y += height;
        }
    }

    /// The end of the blank cells that share a Center Across Selection.
    fn across(&self, s: &Scene, cell: &Cell) -> i32 {
        let mut col = cell.at.col;
        while col + 1 < gridcraft_core::MAX_COLS {
            let next = CellRef::new(cell.at.row, col + 1);
            if !blank(s.sh, next) || s.wb.styles.get(s.sh.style_id(next)).align.h != HAlign::CenterAcross {
                break;
            }
            col += 1;
        }
        self.cols.at(col) + self.cols.size(col)
    }

    /// The room text from `span.0` to `span.1` has when it runs over blank neighbours.
    fn spread(&self, s: &Scene, cell: &Cell, span: (i32, i32)) -> R {
        let r = cell.r;
        let free = |col: u32| {
            let at = CellRef::new(cell.at.row, col);
            blank(s.sh, at) && s.sh.merge_at(at).is_none()
        };
        let (mut x0, mut x1) = (r.x, r.right() - 1);
        let mut col = cell.at.col;
        while x1 < span.1 && col + 1 < gridcraft_core::MAX_COLS && free(col + 1) {
            col += 1;
            x1 += self.cols.size(col);
        }
        let mut col = cell.at.col;
        while x0 > span.0 && col > 0 && free(col - 1) {
            col -= 1;
            x0 -= self.cols.size(col);
        }
        R::new(x0, r.y, x1 - x0, r.h - 1)
    }

    /// Rub out the grid lines under text that runs into the next cells.
    fn join(&self, c: &mut Canvas, cell: &Cell, room: R, filled: &HashSet<CellRef>) {
        let clean = |col: u32| !filled.contains(&CellRef::new(cell.at.row, col));
        for l in self.cols.lines.iter().filter(|l| clean(l.i) && clean(l.i + 1)) {
            let x = l.at + l.size - 1;
            if x >= room.x && x < room.right() {
                c.fill(R::new(x, room.y, 1, room.h), PAPER);
            }
        }
    }

    fn borders(&self, c: &mut Canvas, s: &Scene, cell: &Cell) {
        let (r, b) = (cell.r, &cell.style.borders);
        let end = if cell.at == cell.last { None } else { Some(&s.wb.styles.get(s.sh.style_id(cell.last)).borders) };
        let (right, bottom) = (end.map_or(b.right, |e| e.right), end.map_or(b.bottom, |e| e.bottom));
        let ink = |l: BorderLine| color(s.wb, l.color, INK);
        let across = |c: &mut Canvas, l: BorderLine, y: i32| edge(c, R::new(r.x - 1, y, r.w + 1, 1), l.style, ink(l));
        let down = |c: &mut Canvas, l: BorderLine, x: i32| edge(c, R::new(x, r.y - 1, 1, r.h + 1), l.style, ink(l));
        across(c, b.top, r.y - 1);
        across(c, bottom, r.bottom() - 1);
        down(c, b.left, r.x - 1);
        down(c, right, r.right() - 1);
        for (line, up) in [(b.diag_down, false), (b.diag_up, true)] {
            if !line.is_none() {
                let old = c.clip(c.clipped(r));
                let steps = r.w.max(r.h).max(1);
                for i in 0..steps {
                    let y = r.h * i / steps;
                    c.dot(r.x + r.w * i / steps, if up { r.bottom() - 1 - y } else { r.y + y }, ink(line), 255);
                }
                c.clip(old);
            }
        }
    }

    /// A comment's corner, a filter's button, a tick box.
    fn flags(&self, c: &mut Canvas, s: &Scene, cell: &Cell) {
        let r = cell.r;
        if s.sh.comments.contains_key(&cell.at) {
            for i in 0..5 {
                c.fill(R::new(r.right() - 6 + i, r.y + i, 5 - i, 1), 0xd01010);
            }
        }
        if cell.style.num_fmt.as_str() == "checkbox" && matches!(s.sh.value(cell.at), Value::Bool(_) | Value::Empty) {
            let b = R::new(r.x + r.w / 2 - 6, r.y + r.h / 2 - 6, 13, 13);
            c.sunken(b, LIGHT);
            if s.sh.value(cell.at) == Value::Bool(true) {
                c.tick(b);
            }
        }
        if s.sh.has_filter_button(cell.at) {
            let on = s.sh.autofilter.as_ref().is_some_and(|f| f.criteria.iter().any(|(o, _)| f.range.start.col + o == cell.at.col));
            let b = filter_button(r);
            c.raised(b);
            c.arrow(b.x + FILTER / 2, b.y + b.h / 2, 1, if on { 0x0000ff } else { INK });
        }
    }

    /// Selection, copied cells and references, over the cells of one pane.
    fn marks(&self, c: &mut Canvas, s: &Scene, handle: bool) {
        let active = s.sh.merge_at(s.sel.active).unwrap_or(RangeRef::cell(s.sel.active));
        let hole = self.place(active);
        let clip = c.clipped(c.bounds());
        for range in &s.sel.ranges {
            let r = self.place(*range).cut(clip);
            if s.sel.ranges.len() == 1 && *range == active {
                continue;
            }
            let keep = hole.cut(r);
            if keep.empty() {
                c.tint(r, TINT);
                continue;
            }
            for part in [
                R::new(r.x, r.y, r.w, keep.y - r.y),
                R::new(r.x, keep.bottom() - 1, r.w, r.bottom() - keep.bottom() + 1),
                R::new(r.x, keep.y, keep.x - r.x, keep.h - 1),
                R::new(keep.right() - 1, keep.y, r.right() - keep.right() + 1, keep.h - 1),
            ] {
                c.tint(part, TINT);
            }
        }
        if s.sel.ranges.len() == 1 {
            let r = frame(self.place(s.sel.current()));
            c.frame(r, 2, INK);
            if handle {
                let h = knob(r);
                c.fill(h, PAPER);
                c.fill(R::new(h.x + 1, h.y + 1, h.w - 1, h.h - 1), INK);
            }
        } else {
            c.frame(hole, 1, INK);
        }
        for r in &s.copied {
            let r = frame(self.place(*r));
            c.frame(r, 1, PAPER);
            c.dashed(r, INK);
        }
        for (r, ink) in &s.refs {
            c.frame(frame(self.place(*r)), 1, *ink);
        }
        if let Some(r) = s.target {
            c.dashed(frame(self.place(r)), INK);
        }
    }
}

/// The outline of a range: on the lines around its cells.
pub(crate) fn frame(r: R) -> R {
    R::new(r.x - 1, r.y - 1, r.w + 1, r.h + 1)
}

/// The square to drag for filling, at the corner of a selection's outline.
pub(crate) fn knob(frame: R) -> R {
    R::new(frame.right() - 4, frame.bottom() - 4, 6, 6)
}

pub(crate) fn filter_button(cell: R) -> R {
    let h = FILTER.min(cell.h - 1);
    R::new(cell.right() - 1 - FILTER, cell.bottom() - 1 - h, FILTER, h)
}

/// A border along a one-pixel strip.
fn edge(c: &mut Canvas, r: R, style: BorderStyle, ink: u32) {
    let wide = r.h == 1;
    let shift = |d: i32| if wide { R { y: r.y + d, ..r } } else { R { x: r.x + d, ..r } };
    let dashes: &[i32] = match style {
        BorderStyle::None => return,
        BorderStyle::Double => {
            c.fill(shift(-1), ink);
            c.fill(shift(0), PAPER);
            return c.fill(shift(1), ink);
        }
        BorderStyle::Dashed | BorderStyle::MediumDashed => &[4, 2],
        BorderStyle::Dotted => &[2, 2],
        BorderStyle::Hair => &[1, 1],
        BorderStyle::DashDot | BorderStyle::MediumDashDot | BorderStyle::SlantDashDot => &[6, 2, 2, 2],
        BorderStyle::DashDotDot | BorderStyle::MediumDashDotDot => &[6, 2, 2, 2, 2, 2],
        BorderStyle::Thin | BorderStyle::Medium | BorderStyle::Thick => &[],
    };
    let width = style.width() as i32;
    for d in 0..width {
        let line = shift(d - width / 2);
        let len = if wide { r.w } else { r.h };
        if dashes.is_empty() {
            c.fill(line, ink);
            continue;
        }
        let mut at = 0;
        for (i, step) in dashes.iter().cycle().enumerate() {
            if at >= len {
                break;
            }
            if i % 2 == 0 {
                let n = (*step).min(len - at);
                c.fill(if wide { R::new(line.x + at, line.y, n, 1) } else { R::new(line.x, line.y + at, 1, n) }, ink);
            }
            at += step;
        }
    }
}

/// Underline and strikethrough. `r` starts at the baseline and is as high as the letters.
fn rules(c: &mut Canvas, style: &Style, r: R, ink: u32) {
    let line = |c: &mut Canvas, y: i32| c.fill(R::new(r.x, y, r.w, 1), ink);
    if style.font.underline != Underline::None {
        line(c, r.y + 2);
    }
    if matches!(style.font.underline, Underline::Double | Underline::DoubleAccounting) {
        line(c, r.y + 4);
    }
    if style.font.strike {
        line(c, r.y - r.h / 3);
    }
}

/// Break text at line ends and spaces, and inside words wider than the room.
pub(crate) fn wrap(text: &str, face: Type, room: i32) -> Vec<String> {
    let mut fonts = fonts();
    let mut lines = Vec::new();
    for paragraph in text.split('\n') {
        let (mut line, mut w) = (String::new(), 0);
        for word in paragraph.split_inclusive(' ') {
            let own = fonts.width(face, word.trim_end());
            if w > 0 && w + own > room {
                lines.push(std::mem::take(&mut line));
                w = 0;
            }
            for c in word.chars() {
                let step = fonts.glyph(face, c).advance;
                if w > 0 && w + step > room && c != ' ' {
                    lines.push(std::mem::take(&mut line));
                    w = 0;
                }
                line.push(c);
                w += step;
            }
        }
        lines.push(line);
    }
    for line in &mut lines {
        line.truncate(line.trim_end().len());
    }
    lines
}

/// One letter under another.
fn stacked(c: &mut Canvas, cell: &Cell, t: &Text) {
    let r = cell.r;
    let (ascent, descent) = fonts().line(t.face);
    let text = t.lines.concat();
    let tall = (ascent + descent) * text.chars().count() as i32;
    let mut y = match cell.style.align.v {
        VAlign::Top => r.y,
        VAlign::Bottom => (r.bottom() - 1 - tall).max(r.y),
        _ => (r.y + (r.h - tall) / 2).max(r.y),
    };
    let old = c.clip(c.clipped(R::new(r.x, r.y, r.w - 1, r.h - 1)));
    for ch in text.chars() {
        let w = fonts().glyph(t.face, ch).advance;
        c.write((r.x + (r.w - w) / 2, y + ascent), ch.encode_utf8(&mut [0; 4]), t.face, t.ink);
        y += ascent + descent;
    }
    c.clip(old);
}

fn turned(c: &mut Canvas, cell: &Cell, t: &Text) {
    let r = cell.r;
    let text = t.lines.join(" ");
    let (ascent, descent) = fonts().line(t.face);
    let (w, h) = (f64::from(fonts().width(t.face, &text)), f64::from(ascent + descent));
    let angle = f64::from(cell.style.align.rotation).to_radians();
    let (sin, cos) = (angle.sin().abs(), angle.cos());
    let (bw, bh) = (w * cos + h * sin, w * sin + h * cos);
    let mid = |from: i32, size: i32, own: f64, side: i32| match side {
        0 => f64::from(from + PAD) + own / 2.0,
        1 => f64::from(from) + f64::from(size) / 2.0,
        _ => f64::from(from + size - PAD) - own / 2.0,
    };
    let x = mid(
        r.x,
        r.w - 1,
        bw,
        match t.h {
            HAlign::Left if cell.style.align.h == HAlign::Left => 0,
            HAlign::Right if cell.style.align.h == HAlign::Right => 2,
            // Without an alignment of its own, leaning text starts at the left and upright text is centred.
            _ if cell.style.align.h == HAlign::General && cos > 0.1 => 0,
            _ => 1,
        },
    );
    let y = mid(
        r.y,
        r.h - 1,
        bh,
        match cell.style.align.v {
            VAlign::Top => 0,
            VAlign::Bottom => 2,
            _ => 1,
        },
    );
    // Leaning text may run over its neighbours, but not over other rows.
    let old = c.clip(c.clipped(if cos > 0.1 { R::new(r.x, r.y, r.w * 4, r.h - 1) } else { R::new(r.x, r.y, r.w - 1, r.h - 1) }));
    c.turned((x, y), -angle, &text, t.face, t.ink);
    c.clip(old);
}

impl Canvas {
    /// Text turned by `angle` radians clockwise about its middle.
    pub fn turned(&mut self, mid: (f64, f64), angle: f64, text: &str, face: Type, ink: u32) {
        let (ascent, descent) = fonts().line(face);
        let (w, h) = (fonts().width(face, text).clamp(1, 4000), ascent + descent);
        // Draw the text flat in black on white, then sample it along the turned axes.
        let mut flat = Canvas::new(w, h);
        flat.fill(flat.bounds(), PAPER);
        flat.write((0, ascent), text, face, 0);
        let (sin, cos) = angle.sin_cos();
        let reach = f64::from(w).hypot(f64::from(h)) / 2.0 + 1.0;
        let area = R::new((mid.0 - reach) as i32, (mid.1 - reach) as i32, 2 * reach as i32 + 2, 2 * reach as i32 + 2);
        let area = self.clipped(area);
        let dark = |x: i32, y: i32| if x < 0 || y < 0 || x >= w || y >= h { 0.0 } else { f64::from(255 - (flat.px[(y * w + x) as usize] & 255)) };
        for y in area.y..area.bottom() {
            for x in area.x..area.right() {
                let (dx, dy) = (f64::from(x) + 0.5 - mid.0, f64::from(y) + 0.5 - mid.1);
                let u = dx * cos + dy * sin + f64::from(w) / 2.0 - 0.5;
                let v = dy * cos - dx * sin + f64::from(h) / 2.0 - 0.5;
                let (iu, iv) = (u.floor(), v.floor());
                let (fu, fv) = (u - iu, v - iv);
                let (iu, iv) = (iu as i32, iv as i32);
                let top = dark(iu, iv) * (1.0 - fu) + dark(iu + 1, iv) * fu;
                let low = dark(iu, iv + 1) * (1.0 - fu) + dark(iu + 1, iv + 1) * fu;
                self.dot(x, y, ink, (top * (1.0 - fv) + low * fv) as u8);
            }
        }
    }

    /// The mark in a ticked box of 13 pixels.
    pub fn tick(&mut self, b: R) {
        for i in 0..7 {
            self.fill(R::new(b.x + 3 + i, b.y + if i < 3 { 5 + i } else { 9 - i }, 1, 3), INK);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Scene, wrap};
    use crate::canvas::{Canvas, R};
    use crate::fonts::{UI, fonts};
    use crate::grid::Grid;
    use gridcraft_core::CellRef;
    use gridcraft_engine::Session;
    use serde_json::json;

    /// The cells of a workbook made by `commands`, drawn in a small window.
    fn drawn(commands: &[(&str, serde_json::Value)]) -> (Canvas, Grid) {
        let mut s = Session::new();
        s.new_workbook();
        for (id, params) in commands {
            s.execute(id, params.clone()).unwrap_or_else(|e| panic!("{id}: {e}"));
        }
        let d = s.active().expect("a workbook");
        let si = d.sheet_index();
        let sh = d.wb.sheet(si).expect("a sheet");
        let mut c = Canvas::new(600, 300);
        let mut g = Grid::new();
        g.fit(sh, c.bounds());
        g.draw(&mut c, &Scene { wb: &d.wb, si, sh, sel: &d.selection, copied: vec![], refs: vec![], target: None, arrows: &[] }, true);
        (c, g)
    }

    /// Pixels darker than grid lines inside a cell, away from its edges.
    fn ink(c: &Canvas, g: &Grid, a1: &str) -> usize {
        let r = g.cell(CellRef::parse(a1).expect("a cell")).inset(2);
        (r.y..r.bottom()).flat_map(|y| (r.x..r.right()).map(move |x| (x, y))).filter(|(x, y)| c.px[(y * c.w + x) as usize] & 0xff < 0x90).count()
    }

    #[test]
    fn long_text_runs_over_blank_cells_and_stops_at_full_ones() {
        let long = json!({"cell": "B2", "input": "Rekapitulasi anggaran belanja tahunan kantor"});
        let far = ("selection.set", json!({"range": "H9"}));
        let (c, g) = drawn(&[("cell.set", long.clone()), far.clone()]);
        assert!(ink(&c, &g, "C2") > 0 && ink(&c, &g, "D2") > 0);
        let (c, g) = drawn(&[("cell.set", long), ("cell.set", json!({"cell": "D2", "input": "."})), far]);
        assert!(ink(&c, &g, "C2") > 0);
        assert!(ink(&c, &g, "D2") < 8, "only the full stop shows");
    }

    #[test]
    fn a_number_too_wide_for_its_column_shows_no_digits() {
        let far = ("selection.set", json!({"range": "H9"}));
        let number = ("cell.set", json!({"cell": "B2", "input": "123456789"}));
        let format = ("home.numberFormat", json!({"range": "B2", "code": "#,##0.00"}));
        let (c, g) = drawn(&[number, format, far]);
        assert!(ink(&c, &g, "B2") > 0);
        assert_eq!(ink(&c, &g, "C2") + ink(&c, &g, "A2"), 0, "numbers never leave their cell");
    }

    #[test]
    fn wrapping_keeps_every_letter_within_the_room() {
        let text = "Biaya pemeliharaan jalan\nsangatpanjangsekalitanpaspasi";
        let lines = wrap(text, UI, 60);
        assert_eq!(lines.concat().replace(' ', ""), text.replace([' ', '\n'], ""));
        assert!(lines.iter().all(|l| fonts().width(UI, l) <= 60), "{lines:?}");
    }

    #[test]
    fn turned_text_is_as_tall_as_it_was_wide() {
        let mut c = Canvas::new(200, 200);
        c.fill(c.bounds(), 0xffffff);
        c.turned((100.0, 100.0), -std::f64::consts::FRAC_PI_2, "Kuartal pertama", UI, 0);
        let (mut w, mut h) = (R::default(), R::default());
        for y in 0..200 {
            for x in 0..200 {
                if c.px[(y * 200 + x) as usize] < 0x808080 {
                    w = w.join(R::new(x, 0, 1, 1));
                    h = h.join(R::new(0, y, 1, 1));
                }
            }
        }
        assert!(h.h > 3 * w.w, "{w:?} {h:?}");
    }
}
