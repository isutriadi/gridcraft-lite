//! Working in the cells: selecting, typing, dragging and picking from lists.
use gridcraft_core::{CellRef, MAX_COLS, MAX_ROWS, RangeRef, Value};
use gridcraft_engine::{EngineError, display, regional};
use gridcraft_model::{ObjRef, Sheet, ValidationKind, Workbook};
use serde_json::{Value as Json, json};

use crate::Result;
use crate::app::{ALT, App, CTRL, SHIFT, key_name, told};
use crate::canvas::R;
use crate::chrome::Popup;
use crate::dialogs::{self, FILTERS};
use crate::edit::{Edit, canonical};
use crate::fonts::{Type, UI, fonts};
use crate::form::{self, LINE_H, List};
use crate::grid::Hit;
use crate::lang::tr;
use crate::objects::{self, knobs};
use crate::paint;

/// Smallest side of an object, in pixels.
const SMALL: i32 = 8;

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Drag {
    /// Select from this cell on.
    Cells(CellRef),
    Cols(u32),
    Rows(u32),
    /// Heading edges, and where the pointer took hold of them.
    ColEdge(u32, i32),
    RowEdge(u32, i32),
    /// The fill handle of a range, and what it covers now.
    Fill(RangeRef, RangeRef),
    /// The border of a range, the cell it was taken by, and where the range would go.
    Move(RangeRef, CellRef, RangeRef),
    Refer(CellRef),
    /// Marking text in the cell or the formula bar.
    Text(bool),
    /// An object, where the pointer took hold, its place then, and the side being resized.
    Object(ObjRef, (i32, i32), R, Option<(i32, i32)>),
    /// Offset of the pointer inside a scroll thumb.
    Down(i32),
    Across(i32),
}

/// Rows of typed text: where each begins and ends, by character.
pub(crate) fn rows(chars: &str, face: Type, room: i32) -> Vec<(usize, usize)> {
    let mut fonts = fonts();
    let (mut out, mut from, mut x, mut n) = (Vec::new(), 0, 0, 0);
    for c in chars.chars() {
        if c == '\n' {
            out.push((from, n));
            (from, x) = (n + 1, 0);
        } else {
            let w = fonts.glyph(face, c).advance;
            if x + w > room && n > from {
                out.push((from, n));
                (from, x) = (n, 0);
            }
            x += w;
        }
        n += 1;
    }
    out.push((from, n));
    out
}

/// The row of `rows` the caret is on. At a wrap it is on the later one.
pub(crate) fn row_of(rows: &[(usize, usize)], caret: usize) -> usize {
    rows.iter().rposition(|r| caret >= r.0).unwrap_or(0)
}

/// The place in a row of text nearest to `x`.
fn char_at(edit: &Edit, row: (usize, usize), face: Type, x: i32) -> usize {
    let (mut fonts, mut at) = (fonts(), 0);
    let text = edit.text();
    for (i, c) in text.chars().enumerate().skip(row.0).take(row.1 - row.0) {
        let w = fonts.glyph(face, c).advance;
        if x < at + w / 2 {
            return i;
        }
        at += w;
    }
    row.1
}

/// The list validation of a cell that shows its arrow.
pub(crate) fn has_list(sh: &Sheet, at: CellRef) -> bool {
    sh.validations.iter().any(|v| v.kind == ValidationKind::List && v.in_cell_dropdown && v.ranges.iter().any(|r| r.contains(at)))
}

/// Whether entering a number may widen its column: nobody set the width, and the number is not one
/// that General shortens to fit.
fn too_wide(wb: &Workbook, sh: &Sheet, at: CellRef) -> bool {
    let Some(cell) = sh.cell(at) else { return false };
    let Value::Number(n) = cell.value else { return false };
    let general = wb.styles.get(cell.style).num_fmt.as_str() == "General";
    !sh.cols.get(&at.col).is_some_and(|c| c.custom) && (!general || cell.formula.is_none() && n.fract() == 0.0)
}

impl App {
    pub(crate) fn sheet(&self) -> Option<&Sheet> {
        self.s.active().and_then(|d| d.wb.active())
    }

    fn book(&self) -> Option<(&Workbook, usize)> {
        self.s.active().map(|d| (&*d.wb, d.sheet_index()))
    }

    fn active(&self) -> CellRef {
        self.s.active().map(|d| d.selection.active).unwrap_or_default()
    }

    // ---- Selecting ----

    /// Select a range as text, such as `A1:B2,D4`. The active cell is also where Shift extends from.
    fn select(&mut self, ranges: &str, active: CellRef) {
        self.touched = true;
        if let Err(e) = self.s.execute("selection.set", json!({"range": ranges, "active": active.a1()})) {
            return self.say(&told(&e));
        }
        if let Some(d) = self.s.active_mut() {
            d.selection.anchor = active;
        }
    }

    /// Select from the anchor to `to`, keeping the other areas.
    fn extend(&mut self, anchor: CellRef, to: CellRef) {
        let Some(d) = self.s.active() else { return };
        let mut ranges: Vec<String> = d.selection.ranges.iter().map(RangeRef::a1).collect();
        ranges.pop();
        ranges.push(RangeRef::new(anchor, to).a1());
        let text = ranges.join(",");
        self.select(&text, anchor);
    }

    /// Go to a cell, or extend the selection to it.
    fn go(&mut self, to: CellRef, extend: bool) {
        self.follow = true;
        if extend {
            let anchor = self.s.active().map(|d| d.selection.anchor).unwrap_or_default();
            self.extend(anchor, to);
        } else {
            self.select(&to.a1(), to);
        }
    }

    pub(crate) fn scroll(&mut self, rows: i64, cols: i64) {
        let moved = (rows != 0 && self.grid.rows.scroll(rows)) | (cols != 0 && self.grid.cols.scroll(cols));
        if moved {
            self.moved();
        }
    }

    /// The grid scrolled: lay it out again.
    pub(crate) fn moved(&mut self) {
        self.touched = true;
        self.note = None;
        let area = self.grid.area;
        if let Some(sh) = self.s.active().and_then(|d| d.wb.active()) {
            self.grid.fit(sh, area);
        }
        self.mark(area);
        let first = (self.grid.rows.first, self.grid.cols.first);
        self.places.insert(self.shown.sheet, first);
    }

    // ---- Keyboard in the cells ----

    /// A key that works on the selection. False when it is not one.
    pub(crate) fn cell_key(&mut self, base: u32, mods: u8, typed: Option<char>) -> Result<bool> {
        let shift = mods & SHIFT != 0;
        if self.object.is_some() && mods & (CTRL | ALT) == 0 && self.object_key(base)? {
            return Ok(true);
        }
        if base == 0x20 && mods == SHIFT {
            return Ok(false);
        }
        if let Some(c) = typed {
            self.object = None;
            self.start_edit(Some(&c.to_string()), true);
            return Ok(true);
        }
        if mods & ALT != 0 {
            return Ok(false);
        }
        let ctrl = mods & CTRL != 0;
        let end = std::mem::take(&mut self.end_mode);
        let from = self.tab_from.take();
        let at = self.active();
        let page = (self.grid.rows.page() as i64, self.grid.cols.page() as i64);
        match (base, ctrl) {
            (form::LEFT | form::RIGHT | form::UP | form::DOWN, _) => {
                let (dr, dc) = arrow(base);
                self.command("selection.move", json!({"dr": dr, "dc": dc, "extend": shift, "jump": ctrl || end}))?;
            }
            (form::PAGE_UP | form::PAGE_DOWN, false) => {
                let by = if base == form::PAGE_UP { -page.0 } else { page.0 };
                self.scroll(by, 0);
                self.command("selection.move", json!({"dr": by, "dc": 0, "extend": shift}))?;
            }
            (form::HOME, false) => self.go(CellRef::new(at.row, self.grid.cols.freeze), shift),
            (form::HOME, true) => self.go(CellRef::new(self.grid.rows.freeze, self.grid.cols.freeze), shift),
            (form::END, false) => self.end_mode = !end,
            (form::END, true) => {
                let last = self.sheet().and_then(Sheet::used_range).map(|r| r.end).unwrap_or_default();
                self.go(last, shift);
            }
            (form::ENTER | form::PAD_ENTER, false) => self.next_cell(shift, false, from)?,
            (form::TAB | form::BACKTAB, false) => {
                self.next_cell(shift, true, from)?;
            }
            (form::DELETE, false) if !shift => self.command("edit.clearContents", json!({}))?,
            (form::BACKSPACE, false) => self.start_edit(Some(""), true),
            (0xffbf, false) if !shift => self.start_edit(None, false),
            (form::ESCAPE, _) => {
                self.s.clipboard = None;
                self.s.format_painter = None;
            }
            _ => {
                self.tab_from = from;
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// Enter or Tab: through the selected cells, or to the next one.
    fn next_cell(&mut self, back: bool, tab: bool, from: Option<u32>) -> Result<()> {
        let single = self.s.active().is_none_or(|d| {
            let sel = &d.selection;
            sel.is_single_cell() || d.wb.active().is_some_and(|sh| sel.is_one_merged_cell(sh))
        });
        if !single {
            return self.command("selection.next", json!({"forward": !back, "byRow": tab}));
        }
        let at = self.active();
        let by = if back { -1 } else { 1 };
        if tab {
            self.tab_from = Some(from.unwrap_or(at.col));
            return self.command("selection.move", json!({"dr": 0, "dc": by}));
        }
        match from {
            Some(col) if !back => {
                self.go(CellRef::new((at.row + 1).min(MAX_ROWS - 1), col), false);
                Ok(())
            }
            _ => self.command("selection.move", json!({"dr": by, "dc": 0})),
        }
    }

    fn object_key(&mut self, base: u32) -> Result<bool> {
        let Some(o) = self.object else { return Ok(false) };
        match base {
            form::ESCAPE => self.object = None,
            form::DELETE | form::BACKSPACE => self.delete_object()?,
            form::LEFT | form::RIGHT | form::UP | form::DOWN => {
                let (dy, dx) = arrow(base);
                if let Some(r) = self.object_place(o) {
                    self.place_object(o, R { x: r.x + dx as i32 * 4, y: r.y + dy as i32 * 4, ..r })?;
                }
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    pub(crate) fn delete_object(&mut self) -> Result<()> {
        let Some(o) = self.object.take() else { return Ok(()) };
        self.command("object.delete", json!({"kind": o.kind.name(), "id": o.id}))
    }

    // ---- Typing ----

    /// Begin typing in the active cell. `text` replaces what it holds.
    pub(crate) fn start_edit(&mut self, text: Option<&str>, typed: bool) {
        self.touched = true;
        self.follow = true;
        let Some((wb, si)) = self.book() else { return };
        let at = self.active();
        if let Some(why) = self.s.locked_cell_message(si, at) {
            return self.say(&why);
        }
        let Some(sh) = wb.sheet(si) else { return };
        let old = if display::formula_hidden(wb, sh, at) { String::new() } else { dialogs::cell_input(wb, si, sh, at) };
        let given = text.map(|t| if t.starts_with('=') { crate::edit::local(t, wb, si) } else { t.to_owned() });
        let mut edit = Edit::new(at, si, &old, typed);
        if let Some(t) = given {
            edit.select_all();
            edit.insert(&t);
            if t.ends_with("()") {
                edit.set_caret(edit.len() - 1, false);
            }
        }
        self.edit = Some(edit);
        self.object = None;
    }

    /// Enter what was typed. False when the cell does not take it; typing then goes on.
    pub(crate) fn commit(&mut self) -> bool {
        self.enter("cell.set", json!({}))
    }

    fn enter(&mut self, id: &str, mut params: Json) -> bool {
        let Some(edit) = self.edit.take() else { return true };
        self.touched = true;
        self.go_back(&edit);
        let Some(wb) = self.s.active().map(|d| d.wb.clone()) else { return true };
        let text = edit.text();
        let same = wb.sheet(edit.sheet).is_some_and(|sh| dialogs::cell_input(&wb, edit.sheet, sh, edit.cell) == text);
        if same && id == "cell.set" {
            return true;
        }
        let general = wb.sheet(edit.sheet).is_some_and(|sh| wb.styles.get(sh.style_id(edit.cell)).num_fmt.as_str() == "General");
        let money = regional::typed(&text, &wb).1.filter(|_| general);
        let done = canonical(&text, &wb, edit.sheet).and_then(|input| {
            // The engine must be the only one holding this version, or it copies the sheet.
            drop(wb);
            params["input"] = json!(input);
            if id == "cell.set" {
                params["cell"] = json!(edit.cell.a1());
            }
            let cell = edit.cell;
            let entered = self.s.grouped("Typing", |s| {
                s.execute(id, params)?;
                if id != "cell.set" {
                    return Ok(());
                }
                if let Some(code) = money {
                    s.execute("home.numberFormat", json!({"range": cell.a1(), "code": code}))?;
                }
                if s.active().is_some_and(|d| d.wb.active().is_some_and(|sh| too_wide(&d.wb, sh, cell))) {
                    s.execute("home.autofitColumnWidth", json!({"cell": cell.a1()}))?;
                }
                Ok(())
            });
            match entered {
                Ok(()) => Ok(()),
                Err(EngineError::Confirm(text)) => Err(text),
                Err(e) => Err(told(&e)),
            }
        });
        self.requests();
        if let Err(why) = done {
            self.edit = Some(edit);
            self.fail(&why);
            return false;
        }
        true
    }

    /// Pointing may have led to another sheet.
    fn go_back(&mut self, edit: &Edit) {
        if self.s.active().is_some_and(|d| d.sheet_index() != edit.sheet) {
            let _ = self.s.execute("sheet.activate", json!({"sheet": edit.sheet}));
        }
    }

    pub(crate) fn cancel_edit(&mut self) {
        if let Some(edit) = self.edit.take() {
            self.go_back(&edit);
        }
        self.touched = true;
        self.follow = true;
    }

    pub(crate) fn edit_key(&mut self, base: u32, mods: u8, typed: Option<char>) -> Result<()> {
        let (shift, ctrl, alt) = (mods & SHIFT != 0, mods & CTRL != 0, mods & ALT != 0);
        let Some(edit) = &mut self.edit else { return Ok(()) };
        if let Some(c) = typed {
            edit.insert(&c.to_string());
            return Ok(());
        }
        match base {
            form::ENTER | form::PAD_ENTER if alt => edit.insert("\n"),
            form::ENTER | form::PAD_ENTER if ctrl && shift => {
                self.enter("cell.set", json!({"array": true}));
            }
            form::ENTER | form::PAD_ENTER if ctrl => {
                self.enter("range.fill", json!({}));
            }
            form::ENTER | form::PAD_ENTER | form::TAB | form::BACKTAB => {
                let from = self.tab_from.take();
                if self.commit() {
                    self.next_cell(shift, base == form::TAB || base == form::BACKTAB, from)?;
                }
            }
            form::ESCAPE => self.cancel_edit(),
            0xffbf => edit.typed = !edit.typed,
            0xffc1 => edit.cycle(),
            form::LEFT | form::RIGHT | form::UP | form::DOWN => return self.edit_arrow(base, shift, ctrl),
            _ if edit.key(base, shift, ctrl) => {}
            _ if ctrl => return self.edit_control(base),
            0xffc0 if shift => return self.act("ui:function"),
            _ => {}
        }
        Ok(())
    }

    fn edit_control(&mut self, base: u32) -> Result<()> {
        let Some(edit) = &mut self.edit else { return Ok(()) };
        match key_name(base).as_deref() {
            Some("A") => edit.select_all(),
            Some(key @ ("C" | "X")) => {
                let (from, to) = edit.marked();
                let text: String = edit.text().chars().skip(from).take(to - from).collect();
                if !text.is_empty() {
                    if key == "X" {
                        edit.insert("");
                    }
                    self.s.clipboard = None;
                    self.win.offer(text)?;
                }
            }
            Some("V") => match self.win.offered() {
                Some(text) => edit.insert(text.trim_end_matches(['\r', '\n'])),
                None => self.win.ask_clipboard()?,
            },
            _ => {}
        }
        Ok(())
    }

    fn edit_arrow(&mut self, base: u32, shift: bool, ctrl: bool) -> Result<()> {
        let (dr, dc) = arrow(base);
        let own = self.s.active().map_or(0, |d| d.sheet_index());
        let face = self.edit_face();
        let room = self.edit_room();
        let Some(edit) = &mut self.edit else { return Ok(()) };
        if edit.typed && edit.wants_reference() || edit.point.is_some() {
            let (anchor, end) = edit.point.map_or((edit.cell, edit.cell), |p| (p.anchor, p.end));
            let sh = self.s.active().and_then(|d| d.wb.sheet(own));
            let to = match sh {
                Some(sh) if ctrl => gridcraft_engine::selection::jump(sh, end, dr, dc),
                _ => end.offset_clamped(dr, dc),
            };
            self.refer(if shift { anchor } else { to }, to);
            if self.grid.reveal(to) {
                self.moved();
            }
            return Ok(());
        }
        if edit.typed {
            if self.commit() {
                self.command("selection.move", json!({"dr": dr, "dc": dc}))?;
            }
            return Ok(());
        }
        if dc != 0 {
            edit.key(base, shift, ctrl);
            return Ok(());
        }
        // Up and down go to the same place in the next row of text.
        let text = edit.text();
        let lines = rows(&text, face, room);
        let row = row_of(&lines, edit.caret);
        let x = fonts().width(face, &edit.before(edit.caret).chars().skip(lines[row].0).collect::<String>());
        if let Some(next) = row.checked_add_signed(dr as isize).and_then(|r| lines.get(r)) {
            let at = char_at(edit, *next, face, x);
            edit.set_caret(at, shift);
        }
        Ok(())
    }

    /// Put a reference to these cells in the formula.
    fn refer(&mut self, anchor: CellRef, end: CellRef) {
        self.touched = true;
        let Some(edit) = &mut self.edit else { return };
        let other = self.s.active().filter(|d| d.sheet_index() != edit.sheet).and_then(|d| d.wb.active()).map(|sh| sh.name.as_str());
        edit.refer(anchor, end, other);
    }

    pub(crate) fn insert_function(&mut self, name: &str) {
        if self.edit.is_none() {
            self.start_edit(Some("="), true);
        }
        if let Some(edit) = &mut self.edit {
            if edit.len() == 0 {
                edit.insert("=");
            }
            edit.insert(&format!("{name}()"));
            edit.set_caret(edit.caret - 1, false);
        }
        self.touched = true;
    }

    // ---- Where the typed text is ----

    pub(crate) fn edit_face(&self) -> Type {
        let (Some((wb, _)), Some(e)) = (self.book(), &self.edit) else { return UI };
        wb.sheet(e.sheet).map_or(UI, |sh| paint::face(&wb.styles.get(sh.style_id(e.cell)).font, self.grid.zoom))
    }

    fn edit_room(&self) -> i32 {
        let Some(e) = self.edit.as_ref() else { return 0 };
        if e.in_bar { self.bar_text().w - 8 } else { (self.grid.area.right() - self.grid.cell(e.cell).x - 6).max(60) }
    }

    /// The box over the cell being typed in, empty while it is out of sight.
    pub(crate) fn edit_box(&self) -> R {
        let Some(e) = self.edit.as_ref().filter(|e| self.s.active().is_some_and(|d| d.sheet_index() == e.sheet)) else { return R::default() };
        let cell = self.sheet().and_then(|sh| sh.merge_at(e.cell)).map_or_else(|| self.grid.cell(e.cell), |m| self.grid.whole(m));
        let (cells, face, room) = (self.grid.cells(), self.edit_face(), self.edit_room());
        let text = e.text();
        let lines = rows(&text, face, room);
        let widest = lines.iter().map(|l| fonts().width(face, &text.chars().skip(l.0).take(l.1 - l.0).collect::<String>())).max();
        let line = self.edit_line(face);
        let (w, h) = (widest.unwrap_or(0) + 7, lines.len() as i32 * line + 1);
        R::new(cell.x - 1, cell.y - 1, w.max(cell.w).min(cells.right() - cell.x) + 1, h.max(cell.h).min(cells.bottom() - cell.y) + 1).cut(cells)
    }

    pub(crate) fn edit_line(&self, face: Type) -> i32 {
        let (up, down) = fonts().line(face);
        up + down + 1
    }

    /// The first row of text the formula bar shows.
    pub(crate) fn bar_row(&self, lines: &[(usize, usize)]) -> usize {
        self.edit.as_ref().map_or(0, |e| row_of(lines, e.caret))
    }

    pub(crate) fn press_text(&mut self, x: i32, y: i32) {
        self.point_text(x, y, true, false);
    }

    /// Move the caret to the pointer.
    fn point_text(&mut self, x: i32, y: i32, in_bar: bool, extend: bool) {
        self.touched = true;
        let (area, face) = if in_bar { (self.bar_text(), UI) } else { (self.edit_box(), self.edit_face()) };
        let line = self.edit_line(face);
        let room = if in_bar { area.w - 8 } else { self.edit_room() };
        let Some(text) = self.edit.as_ref().map(Edit::text) else { return };
        let lines = rows(&text, face, room);
        let row = if in_bar { self.bar_row(&lines) } else { ((y - area.y) / line).clamp(0, lines.len() as i32 - 1) as usize };
        if let Some(edit) = &mut self.edit {
            let at = char_at(edit, lines[row], face, x - area.x - 3);
            edit.typed = false;
            edit.set_caret(at, extend);
        }
    }

    // ---- Mouse in the cells ----

    /// The arrow beside a cell with a list to pick from.
    pub(crate) fn list_button(&self) -> Option<R> {
        let sh = self.sheet()?;
        let at = self.active();
        if self.edit.is_some() || !has_list(sh, at) {
            return None;
        }
        let r = self.grid.place(sh.merge_at(at).unwrap_or(RangeRef::cell(at)));
        let h = 17.min(r.h + 2);
        let x = (r.right() + 1).min(self.grid.cells().right() - 16);
        Some(R::new(x, r.bottom() - h + 1, 16, h)).filter(|b| b.cut(self.grid.cells()) == *b)
    }

    /// The outline of the selection when it is one range.
    fn outline(&self) -> Option<(RangeRef, R)> {
        let d = self.s.active().filter(|d| d.selection.ranges.len() == 1)?;
        let r = d.selection.current();
        Some((r, paint::frame(self.grid.place(r))))
    }

    pub(crate) fn click_grid(&mut self, x: i32, y: i32, double: bool, held: (bool, bool)) -> Result<()> {
        if self.edit.is_some() {
            if self.edit_box().has(x, y) {
                self.point_text(x, y, false, held.0);
                if let Some(e) = &mut self.edit {
                    e.in_bar = false;
                }
                self.drag = Some(Drag::Text(false));
                return Ok(());
            }
            if self.edit.as_ref().is_some_and(Edit::wants_reference)
                && let Some(Hit::Cell(at)) = self.grid.hit(x, y)
            {
                let anchor = self.edit.as_ref().and_then(|e| e.point).filter(|_| held.0).map_or(at, |p| p.anchor);
                self.refer(anchor, at);
                self.drag = Some(Drag::Refer(anchor));
                return Ok(());
            }
            if !self.commit() {
                return Ok(());
            }
        }
        if self.list_button().is_some_and(|b| b.has(x, y)) {
            self.pick_list();
            return Ok(());
        }
        if self.click_object(x, y, double) || self.click_marks(x, y, double, held)? {
            return Ok(());
        }
        let Some(hit) = self.grid.hit(x, y) else { return Ok(()) };
        if let Hit::Cell(at) = hit {
            return self.click_cell(at, (x, y), double, held);
        }
        self.click_heading(hit, (x, y), double, held)
    }

    fn click_object(&mut self, x: i32, y: i32, double: bool) -> bool {
        if !self.grid.cells().has(x, y) {
            return false;
        }
        if let Some(o) = self.object
            && let Some(r) = self.object_place(o)
            && let Some((side, _)) = knobs(r).find(|(_, k)| k.inset(-2).has(x, y))
        {
            self.pointer = (x, y);
            self.drag = Some(Drag::Object(o, (x, y), r, Some(side)));
            return true;
        }
        let hit = self.sheet().and_then(|sh| objects::hit(&self.grid, sh, x, y));
        self.object = hit;
        let Some((o, r)) = hit.and_then(|o| self.object_place(o).map(|r| (o, r))) else { return false };
        if double {
            let name = match o.kind.name() {
                "chart" => "ui:chartOptions",
                "shape" => "ui:shapeText",
                _ => "ui:objectSize",
            };
            if let Err(e) = self.act(name) {
                self.say(&e.to_string());
            }
        } else {
            self.pointer = (x, y);
            self.drag = Some(Drag::Object(o, (x, y), r, None));
        }
        true
    }

    /// The fill handle and the border of the selection.
    fn click_marks(&mut self, x: i32, y: i32, double: bool, held: (bool, bool)) -> Result<bool> {
        let Some((range, frame)) = self.outline().filter(|_| self.grid.cells().has(x, y) && held == (false, false)) else { return Ok(false) };
        if paint::knob(frame).inset(-1).has(x, y) {
            if double {
                self.fill_beside(range)?;
            } else {
                self.drag = Some(Drag::Fill(range, range));
            }
            return Ok(true);
        }
        // Small cells keep their inside for selecting.
        let edge = frame.inset(-1).has(x, y) && !frame.inset(2).has(x, y) && !double;
        if edge && !range.is_full_rows() && !range.is_full_cols() {
            let at = self.grid.near(x, y);
            let at = CellRef::new(at.row.clamp(range.start.row, range.end.row), at.col.clamp(range.start.col, range.end.col));
            self.drag = Some(Drag::Move(range, at, range));
            return Ok(true);
        }
        Ok(false)
    }

    /// A double click on the fill handle fills as far down as the column beside goes.
    fn fill_beside(&mut self, range: RangeRef) -> Result<()> {
        let Some(sh) = self.sheet() else { return Ok(()) };
        let filled = |col: u32, row: u32| sh.cell(CellRef::new(row, col)).is_some_and(gridcraft_model::Cell::has_content);
        let below = range.end.row + 1;
        let beside = [range.start.col.checked_sub(1), Some(range.end.col + 1)].into_iter().flatten().find(|c| *c < MAX_COLS && filled(*c, below));
        let Some(col) = beside else { return Ok(()) };
        let last = (below..MAX_ROWS).take_while(|r| filled(col, *r)).last().unwrap_or(range.end.row);
        let target = RangeRef::new(range.start, CellRef::new(last, range.end.col));
        self.command("edit.autoFill", json!({"source": range.a1(), "target": target.a1()}))
    }

    fn click_cell(&mut self, at: CellRef, (x, y): (i32, i32), double: bool, (shift, ctrl): (bool, bool)) -> Result<()> {
        let button = self.sheet().is_some_and(|sh| sh.has_filter_button(at)) && paint::filter_button(self.grid.cell(at)).has(x, y);
        if button {
            self.filter_list(at);
            return Ok(());
        }
        if double {
            self.start_edit(None, false);
            return Ok(());
        }
        if shift {
            let anchor = self.s.active().map(|d| d.selection.anchor).unwrap_or(at);
            self.extend(anchor, at);
            self.drag = Some(Drag::Cells(anchor));
            return Ok(());
        }
        let text = self.with_others(ctrl, &at.a1());
        self.select(&text, at);
        self.drag = Some(Drag::Cells(at));
        Ok(())
    }

    /// Ctrl adds to what is selected.
    fn with_others(&self, ctrl: bool, range: &str) -> String {
        let old = self.s.active().filter(|_| ctrl).map(|d| d.selection.a1() + ",").unwrap_or_default();
        old + range
    }

    fn click_heading(&mut self, hit: Hit, (x, y): (i32, i32), double: bool, (shift, ctrl): (bool, bool)) -> Result<()> {
        let anchor = self.s.active().map(|d| d.selection.anchor).unwrap_or_default();
        self.pointer = (x, y);
        match hit {
            Hit::ColEdge(col) if double => return self.command("home.autofitColumnWidth", json!({"cols": self.lines_of(col, true)})),
            Hit::RowEdge(row) if double => return self.command("home.autofitRowHeight", json!({"rows": self.lines_of(row, false)})),
            Hit::ColEdge(col) => self.drag = Some(Drag::ColEdge(col, x)),
            Hit::RowEdge(row) => self.drag = Some(Drag::RowEdge(row, y)),
            Hit::Col(col) => {
                let from = if shift { anchor.col } else { col };
                let text = self.with_others(ctrl && !shift, &RangeRef::cols(from.min(col), from.max(col)).a1());
                self.select(&text, CellRef::new(0, from));
                self.drag = Some(Drag::Cols(from));
            }
            Hit::Row(row) => {
                let from = if shift { anchor.row } else { row };
                let text = self.with_others(ctrl && !shift, &RangeRef::rows(from.min(row), from.max(row)).a1());
                self.select(&text, CellRef::new(from, 0));
                self.drag = Some(Drag::Rows(from));
            }
            _ => {
                let at = self.active();
                self.select(&RangeRef::cols(0, MAX_COLS - 1).a1(), at);
            }
        }
        Ok(())
    }

    /// The selected whole columns or rows with this one, or it alone, as `B:D`.
    fn lines_of(&self, line: u32, cols: bool) -> String {
        let all = |r: &&RangeRef| {
            if cols {
                r.is_full_cols() && r.start.col <= line && line <= r.end.col
            } else {
                r.is_full_rows() && r.start.row <= line && line <= r.end.row
            }
        };
        let chosen = self.s.active().and_then(|d| d.selection.ranges.iter().find(all).copied());
        chosen.unwrap_or(if cols { RangeRef::cols(line, line) } else { RangeRef::rows(line, line) }).a1()
    }

    pub(crate) fn right_click(&mut self, x: i32, y: i32) {
        if self.edit.is_some() && !self.commit() {
            return;
        }
        if let Some(i) = self.tab_at(x, y) {
            let _ = self.s.execute("sheet.activate", json!({"sheet": i}));
            return self.tab_menu(x, y);
        }
        if self.status_rect().has(x, y) {
            return self.total_list();
        }
        if !self.grid.area.has(x, y) {
            return;
        }
        self.object = self.sheet().and_then(|sh| objects::hit(&self.grid, sh, x, y)).filter(|_| self.grid.cells().has(x, y));
        if let Some(o) = self.object {
            return self.object_menu(o, x, y);
        }
        let inside = |c: CellRef| self.s.active().is_some_and(|d| d.selection.contains(c));
        match self.grid.hit(x, y) {
            Some(Hit::Cell(at)) if !inside(at) => self.select(&at.a1(), at),
            Some(Hit::Col(col) | Hit::ColEdge(col)) if !inside(CellRef::new(MAX_ROWS - 1, col)) => {
                self.select(&RangeRef::cols(col, col).a1(), CellRef::new(0, col));
            }
            Some(Hit::Row(row) | Hit::RowEdge(row)) if !inside(CellRef::new(row, MAX_COLS - 1)) => {
                self.select(&RangeRef::rows(row, row).a1(), CellRef::new(row, 0));
            }
            _ => {}
        }
        self.context(x, y);
    }

    // ---- Dragging ----

    pub(crate) fn drag_to(&mut self, x: i32, y: i32) {
        let Some(drag) = self.drag else { return };
        self.touched = true;
        self.pointer = (x, y);
        match drag {
            Drag::Down(grab) => return self.scroll_to(y - grab, true),
            Drag::Across(grab) => return self.scroll_to(x - grab, false),
            Drag::Text(in_bar) => return self.point_text(x, y, in_bar, true),
            Drag::ColEdge(..) | Drag::RowEdge(..) | Drag::Object(..) => return,
            _ => {}
        }
        // Past an edge, the cells scroll along with the pointer.
        let cells = self.grid.cells();
        let over = |pos: i32, low: i32, high: i32| i64::from((pos >= high) as i32 - (pos < low) as i32);
        let (down, across) = (over(y, cells.y, cells.bottom()), over(x, cells.x, cells.right()));
        self.scroll(if matches!(drag, Drag::Cols(_)) { 0 } else { down }, if matches!(drag, Drag::Rows(_)) { 0 } else { across });
        let at = self.grid.near(x, y);
        match drag {
            Drag::Cells(anchor) if self.s.active().is_some_and(|d| d.selection.moving_end() != at) => self.extend(anchor, at),
            Drag::Refer(anchor) => self.refer(anchor, at),
            Drag::Cols(from) => self.extend_lines(RangeRef::cols(from.min(at.col), from.max(at.col)), CellRef::new(0, from)),
            Drag::Rows(from) => self.extend_lines(RangeRef::rows(from.min(at.row), from.max(at.row)), CellRef::new(from, 0)),
            Drag::Fill(source, _) => self.drag = Some(Drag::Fill(source, fill_target(source, at))),
            Drag::Move(source, grab, _) => {
                let shift =
                    |a: u32, b: u32, low: u32, high: u32, max: u32| (i64::from(b) - i64::from(a)).clamp(-i64::from(low), i64::from(max - 1 - high));
                let dr = shift(grab.row, at.row, source.start.row, source.end.row, MAX_ROWS);
                let dc = shift(grab.col, at.col, source.start.col, source.end.col, MAX_COLS);
                let to = RangeRef::new(source.start.offset_clamped(dr, dc), source.end.offset_clamped(dr, dc));
                self.drag = Some(Drag::Move(source, grab, to));
            }
            _ => {}
        }
    }

    fn extend_lines(&mut self, range: RangeRef, active: CellRef) {
        let Some(d) = self.s.active() else { return };
        if d.selection.current() != range {
            let mut all: Vec<String> = d.selection.ranges.iter().map(RangeRef::a1).collect();
            all.pop();
            all.push(range.a1());
            let text = all.join(",");
            self.select(&text, active);
        }
    }

    /// The button came up: do what the drag was for.
    pub(crate) fn drop_drag(&mut self, drag: Drag, x: i32, y: i32) -> Result<()> {
        let zoom = self.grid.zoom;
        self.guided = true;
        match drag {
            Drag::ColEdge(col, from) if x != from => {
                let width = (f64::from(self.grid.cols.size(col) + x - from) / zoom).max(0.0);
                self.command("home.columnWidth", json!({"cols": self.lines_of(col, true), "width": width}))
            }
            Drag::RowEdge(row, from) if y != from => {
                let height = (f64::from(self.grid.rows.size(row) + y - from) / zoom).max(0.0);
                self.command("home.rowHeight", json!({"rows": self.lines_of(row, false), "height": height}))
            }
            Drag::Fill(source, target) if target != source => {
                let inside = source.contains(target.start) && source.contains(target.end);
                if inside {
                    // Dragged back over itself: clear what is left out.
                    let rest = if target.end.row < source.end.row {
                        RangeRef::new(CellRef::new(target.end.row + 1, source.start.col), source.end)
                    } else {
                        RangeRef::new(CellRef::new(source.start.row, target.end.col + 1), source.end)
                    };
                    return self.command("edit.clearContents", json!({"range": rest.a1()}));
                }
                self.command("edit.autoFill", json!({"source": source.a1(), "target": target.a1()}))
            }
            Drag::Move(source, _, to) if to != source => self.command("range.move", json!({"range": source.a1(), "to": to.start.a1()})),
            // A click on the border without a drag selects the cell.
            Drag::Move(..) => {
                let at = self.grid.near(x, y);
                self.select(&at.a1(), at);
                Ok(())
            }
            Drag::Object(o, grab, r, side) if (x, y) != grab => self.place_object(o, dragged(r, (x - grab.0, y - grab.1), side)),
            Drag::Cells(_) | Drag::Cols(_) | Drag::Rows(_) if self.s.format_painter.is_some() => {
                let to = self.s.active().map(|d| d.selection.current().a1());
                let done = self.command("edit.formatPainter", json!({"apply": to}));
                self.s.format_painter = None;
                done
            }
            _ => Ok(()),
        }
    }

    // ---- Objects ----

    /// Where an object is, or where a drag has taken it.
    pub(crate) fn object_place(&self, o: ObjRef) -> Option<R> {
        self.sheet().and_then(|sh| sh.object_anchor(o)).map(|a| self.grid.object(&a))
    }

    pub(crate) fn place_object(&mut self, o: ObjRef, r: R) -> Result<()> {
        let cells = self.grid.cells();
        let r = R { x: r.x.max(cells.x), y: r.y.max(cells.y), ..r };
        let at = self.grid.near(r.x, r.y);
        let cell = self.grid.cell(at);
        let px = |v: i32| f64::from(v) / self.grid.zoom;
        let mut params = json!({"kind": o.kind.name(), "id": o.id, "at": at.a1(), "dx": px(r.x - cell.x), "dy": px(r.y - cell.y)});
        if self.object_place(o).is_none_or(|old| (old.w, old.h) != (r.w, r.h)) {
            (params["width"], params["height"]) = (json!(px(r.w)), json!(px(r.h)));
        }
        self.command("object.move", params)?;
        self.follow = false;
        Ok(())
    }

    pub(crate) fn select_newest(&mut self) {
        self.object = self.sheet().and_then(|sh| objects::all(sh).into_iter().max_by_key(|o| o.id));
        self.touched = true;
    }

    // ---- Lists on the sheet ----

    fn popup_list(&mut self, act: &'static str, items: Vec<String>, below: R) {
        let below = R { w: below.w.max(120), ..below };
        let sel = (!items.is_empty()).then_some(0);
        let list = List::drop(items, false, sel, below, self.c.bounds());
        self.mark(list.r);
        self.popup = Some(Popup::List { act, list });
    }

    /// The values of a filtered column.
    fn filter_list(&mut self, at: CellRef) {
        self.select(&at.a1(), at);
        let Some((wb, si)) = self.book() else { return };
        let Some(sh) = wb.sheet(si) else { return };
        let table = sh.tables.iter().map(|t| t.range).find(|r| r.contains(at));
        let Some(range) = sh.autofilter.as_ref().map(|f| f.range).filter(|r| r.contains(at)).or(table) else { return };
        let mut items: Vec<String> = FILTERS.iter().map(|t| tr(t).to_owned()).collect();
        items.extend(dialogs::texts(wb, sh, at.col, range.start.row + 1..=range.end.row));
        let below = self.grid.cell(at);
        self.popup_list("filter", items, below);
    }

    pub(crate) fn filter(&mut self, mut params: Json) {
        params["column"] = json!(gridcraft_core::col_to_letters(self.active().col));
        if let Some((wb, _)) = self.book() {
            for id in ["value", "value2"] {
                if let Some(Json::String(v)) = params.get_mut("custom").and_then(|c| c.get_mut(id)) {
                    let (text, _) = regional::typed(v, wb);
                    text.strip_prefix('\'').unwrap_or(&text).clone_into(v);
                }
            }
        }
        if let Err(e) = self.command("data.filterBy", params) {
            self.say(&e.to_string());
        }
    }

    /// Apply an item of the list, found by its place because the first ones are not values.
    pub(crate) fn choose_filter(&mut self, item: &str) {
        match FILTERS.iter().position(|t| tr(t) == item) {
            Some(0) => self.filter(json!({"clear": true})),
            Some(n @ (1 | 2)) => self.show(dialogs::custom_filter(n == 1)),
            Some(3) => self.filter(json!({"values": [], "blanks": true})),
            Some(_) => self.filter(json!({"custom": {"op": "<>", "value": ""}})),
            None => self.filter(json!({"values": [item], "blanks": false})),
        }
    }

    /// What the cell may hold, or else what its column holds already.
    pub(crate) fn pick_list(&mut self) {
        let at = self.active();
        let listed = self.sheet().is_some_and(|sh| has_list(sh, at));
        let items: Vec<String> = if listed {
            let v = self.s.execute("data.validationList", json!({})).unwrap_or_default();
            v["items"].as_array().into_iter().flatten().filter_map(|i| i.as_str().map(str::to_owned)).collect()
        } else {
            let Some((wb, si)) = self.book() else { return };
            let Some(sh) = wb.sheet(si) else { return };
            let region = gridcraft_engine::selection::current_region(sh, at);
            dialogs::texts(wb, sh, at.col, region.start.row..=region.end.row)
        };
        if items.is_empty() {
            return self.say("The column has nothing to pick from");
        }
        let below = self.grid.cell(at);
        self.popup_list("pick", items, below);
    }

    // ---- Comments ----

    /// Show the comment of the cell under the pointer.
    pub(crate) fn hover(&mut self, x: i32, y: i32) {
        let over = match self.grid.hit(x, y) {
            Some(Hit::Cell(at)) if self.grid.cells().has(x, y) && self.edit.is_none() => Some(at),
            _ => None,
        };
        let at = over.filter(|c| self.sheet().is_some_and(|sh| sh.comments.contains_key(c)));
        if at == self.note.map(|n| n.0) {
            return;
        }
        if let Some((_, r)) = self.note.take() {
            self.mark(r);
        }
        if let Some(at) = at {
            let lines = self.note_lines(at).len() as i32;
            let cell = self.grid.cell(at);
            let r = R::new((cell.right() + 8).min(self.c.w - 180), (cell.y - 6).max(self.grid.area.y), 176, lines * LINE_H + 8);
            self.note = Some((at, r));
            self.mark(r);
        }
    }

    pub(crate) fn note_lines(&self, at: CellRef) -> Vec<String> {
        let text = self.sheet().and_then(|sh| sh.comments.get(&at)).map(|c| c.text.as_str()).unwrap_or_default();
        let mut lines = paint::wrap(text, UI, 164);
        lines.truncate(12);
        lines
    }
}

/// Rows and columns an arrow key moves.
fn arrow(key: u32) -> (i64, i64) {
    match key {
        form::LEFT => (0, -1),
        form::RIGHT => (0, 1),
        form::UP => (-1, 0),
        _ => (1, 0),
    }
}

/// What the fill handle covers with the pointer at `at`: along rows or columns, whichever is further.
fn fill_target(source: RangeRef, at: CellRef) -> RangeRef {
    let past = |v: u32, low: u32, high: u32| i64::from(v.saturating_sub(high)).max(i64::from(low.saturating_sub(v)));
    let (dr, dc) = (past(at.row, source.start.row, source.end.row), past(at.col, source.start.col, source.end.col));
    if (dr, dc) == (0, 0) {
        // Back inside: the part up to the pointer stays.
        let (r, c) = (source.end.row - at.row, source.end.col - at.col);
        let end = if r >= c { CellRef::new(at.row, source.end.col) } else { CellRef::new(source.end.row, at.col) };
        return RangeRef::new(source.start, end);
    }
    if dr >= dc {
        RangeRef::new(CellRef::new(at.row.min(source.start.row), source.start.col), CellRef::new(at.row.max(source.end.row), source.end.col))
    } else {
        RangeRef::new(CellRef::new(source.start.row, at.col.min(source.start.col)), CellRef::new(source.end.row, at.col.max(source.end.col)))
    }
}

/// An object's rectangle after a drag by `by`, moved whole or by one side or corner.
pub(crate) fn dragged(r: R, by: (i32, i32), side: Option<(i32, i32)>) -> R {
    let Some((col, row)) = side else { return R { x: r.x + by.0, y: r.y + by.1, ..r } };
    let along = |at: i32, size: i32, by: i32, side: i32| match side {
        0 => {
            let by = by.min(size - SMALL);
            (at + by, size - by)
        }
        2 => (at, (size + by).max(SMALL)),
        _ => (at, size),
    };
    let ((x, w), (y, h)) = (along(r.x, r.w, by.0, col), along(r.y, r.h, by.1, row));
    R::new(x, y, w, h)
}

#[cfg(test)]
mod tests {
    use super::{dragged, fill_target, row_of, rows};
    use crate::canvas::R;
    use crate::fonts::UI;
    use gridcraft_core::{CellRef, RangeRef};

    #[test]
    fn long_text_wraps_and_keeps_every_character() {
        let text = "satu dua tiga\nempat lima enam tujuh";
        let lines = rows(text, UI, 60);
        assert!(lines.len() > 3);
        assert_eq!(lines.first().map(|l| l.0), Some(0));
        assert_eq!(lines.last().map(|l| l.1), Some(text.len()));
        for pair in lines.windows(2) {
            let gap = pair[1].0 - pair[0].1;
            assert!(gap == 0 || text.as_bytes()[pair[0].1] == b'\n', "{pair:?}");
        }
        assert_eq!(row_of(&lines, 0), 0);
        assert_eq!(row_of(&lines, text.len()), lines.len() - 1);
    }

    #[test]
    fn filling_goes_one_way() {
        let source = RangeRef::parse("B2:C3").expect("a range");
        let to = |a1: &str| fill_target(source, CellRef::parse(a1).expect("a cell")).a1();
        assert_eq!(to("D9"), "B2:C9");
        assert_eq!(to("G4"), "B2:G3");
        assert_eq!(to("A1"), "B1:C3");
        assert_eq!(to("C2"), "B2:C2");
        assert_eq!(to("C3"), "B2:C3");
    }

    #[test]
    fn resizing_keeps_the_other_side() {
        let r = R::new(100, 50, 80, 40);
        assert_eq!(dragged(r, (10, -5), None), R::new(110, 45, 80, 40));
        assert_eq!(dragged(r, (10, 7), Some((2, 2))), R::new(100, 50, 90, 47));
        let left = dragged(r, (500, 0), Some((0, 1)));
        assert_eq!((left.right(), left.h), (r.right(), r.h));
        assert!(left.w > 0);
    }
}
