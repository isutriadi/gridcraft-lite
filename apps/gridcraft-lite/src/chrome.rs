//! Everything around the cells: menus, toolbars, formula bar, sheet tabs, scroll bars and the status bar.
use std::sync::Arc;

use gridcraft_core::{MAX_COLS, MAX_ROWS, RangeRef, Value};
use gridcraft_engine::display;
use gridcraft_model::{CalcMode, HAlign, ObjRef, Sheet, Style, Underline, Visibility};
use serde_json::json;

use crate::app::{App, Shown};
use crate::audit::draw_pages;
use crate::canvas::{Canvas, DARK, FACE, INK, LIGHT, R, SELECT, SHADE};
use crate::cells::{Drag, dragged, row_of, rows};
use crate::colors::{self, Picked, Picker};
use crate::dialogs::{self, BORDERS, SIZES, value_of};
use crate::edit::Edit;
use crate::fonts::{Type, UI, UI_BOLD, fonts};
use crate::form::{self, LINE_H, List};
use crate::icons;
use crate::lang::tr;
use crate::menu::{self, BARS, Item, MENUS, Tool};
use crate::paint::{self, Scene};
use crate::{Result, TITLE};

const MENU_H: i32 = 22;
const BAR_H: i32 = 26;
const FORMULA_H: i32 = 24;
const TAB_H: i32 = 18;
const STATUS_H: i32 = 22;
const SCROLL: i32 = 16;
const ITEM_H: i32 = 20;
const LINE_ITEM_H: i32 = 8;
/// Widths of the status bar's boxes: mode, message, statistic, End.
const CELLS: [i32; 4] = [66, 0, 190, 42];
const NAME_W: i32 = 84;
/// Height of the strips compared to find which part of the grid really changed.
const BAND: i32 = 8;
const TOTALS: [(&str, &str); 6] =
    [("Average", "average"), ("Count", "count"), ("Count Numbers", "numbers"), ("Max", "max"), ("Min", "min"), ("Sum", "sum")];

pub(crate) struct Entry {
    label: String,
    keys: &'static str,
    act: String,
    gray: bool,
    ticked: bool,
}

pub(crate) enum Popup {
    Menu { index: Option<usize>, entries: Vec<Entry>, sel: Option<usize>, r: R },
    List { act: &'static str, list: List },
    Colors { act: &'static str, picker: Picker },
}

impl Popup {
    pub fn area(&self) -> R {
        match self {
            Self::Menu { r, .. } => *r,
            Self::List { list, .. } => list.r,
            Self::Colors { picker, .. } => picker.r,
        }
    }
}

/// How a toolbar control looks now.
#[derive(Clone, Default, PartialEq)]
pub(crate) struct Face {
    text: String,
    down: bool,
    gray: bool,
}

#[derive(Clone, Default, PartialEq)]
pub(crate) struct Status {
    cells: [String; 4],
    /// Name box and formula bar: text, caret and the other end of the marked text.
    bar: (String, String, Option<(usize, usize)>),
    tabs: Vec<(usize, String, R, bool)>,
    thumbs: [R; 2],
}

fn entry_h(e: &Entry) -> i32 {
    if e.label.is_empty() { LINE_ITEM_H } else { ITEM_H }
}

fn tool_width(tool: &Tool) -> i32 {
    match tool {
        Tool::Button { .. } => 24,
        Tool::Combo { w, .. } => w + 4,
        Tool::Gap => 8,
    }
}

fn step(entries: &[Entry], from: Option<usize>, back: bool) -> Option<usize> {
    let n = entries.len();
    let start = from.unwrap_or(if back { 0 } else { n.checked_sub(1)? });
    (1..=n).map(|k| if back { (start + n - k) % n } else { (start + k) % n }).find(|i| !entries[*i].label.is_empty())
}

/// Views and modes with a tick in the menus.
fn ticked(sh: &Sheet, manual: bool, pages: bool, act: &str) -> bool {
    match act {
        "view.gridlines" => sh.show_gridlines,
        "view.headings" => sh.show_headings,
        "formulas.showFormulas" => sh.show_formulas,
        "view.showZeros" => sh.show_zeros,
        "ui:freeze" => sh.freeze.is_some(),
        "ui:automatic" => !manual,
        "data.filter" => sh.autofilter.is_some(),
        "ui:pageBreaks" => pages,
        _ => false,
    }
}

impl App {
    fn top(&self) -> i32 {
        MENU_H + BAR_H * BARS.len() as i32
    }

    pub(crate) fn formula_rect(&self) -> R {
        R::new(0, self.top(), self.c.w, FORMULA_H)
    }

    fn name_box(&self) -> R {
        R::new(4, self.top() + 2, NAME_W, FORMULA_H - 4)
    }

    /// Cancel, Enter and Insert Function.
    fn formula_button(&self, i: i32) -> R {
        R::new(NAME_W + 12 + i * 22, self.top() + 2, 21, FORMULA_H - 4)
    }

    pub(crate) fn bar_text(&self) -> R {
        let x = NAME_W + 82;
        R::new(x, self.top() + 2, self.c.w - x - 4, FORMULA_H - 4)
    }

    fn grid_area(&self) -> R {
        let y = self.formula_rect().bottom();
        R::new(0, y, self.c.w - SCROLL, self.c.h - STATUS_H - TAB_H - y)
    }

    pub(crate) fn status_rect(&self) -> R {
        R::new(0, self.c.h - STATUS_H, self.c.w, STATUS_H)
    }

    /// One box of the status bar. The message takes the width the others leave.
    fn cell_rect(&self, index: usize) -> R {
        let bar = self.status_rect();
        let rest = bar.w - 2 - CELLS.iter().map(|w| w + 2).sum::<i32>();
        let width = |w: i32| if w == 0 { rest.max(0) } else { w };
        let x = 2 + CELLS[..index].iter().map(|w| width(*w) + 2).sum::<i32>();
        R::new(x, bar.y + 2, width(CELLS[index]), STATUS_H - 4)
    }

    /// The sheet tabs with their arrows, left of the scroll bar.
    fn tab_strip(&self) -> R {
        R::new(0, self.c.h - STATUS_H - TAB_H, self.c.w * 11 / 20, TAB_H)
    }

    fn tool_rect(&self, bar: usize, index: usize) -> R {
        let x = 4 + BARS[bar][..index].iter().map(tool_width).sum::<i32>();
        R::new(x, MENU_H + bar as i32 * BAR_H + 1, tool_width(&BARS[bar][index]), BAR_H - 2)
    }

    fn tools() -> impl Iterator<Item = (usize, usize, &'static Tool)> {
        BARS.iter().enumerate().flat_map(|(b, bar)| bar.iter().enumerate().map(move |(i, t)| (b, i, t)))
    }

    pub(crate) fn tool_at(&self, x: i32, y: i32) -> Option<(usize, usize)> {
        Self::tools().find(|(b, i, t)| !matches!(t, Tool::Gap) && self.tool_rect(*b, *i).has(x, y)).map(|(b, i, _)| (b, i))
    }

    fn find_tool(&self, name: &str) -> Option<((usize, usize), R)> {
        let wanted = |t: &Tool| matches!(t, Tool::Button { act, .. } | Tool::Combo { act, .. } if act.strip_prefix("ui:") == Some(name));
        Self::tools().find(|(_, _, t)| wanted(t)).map(|(b, i, _)| ((b, i), self.tool_rect(b, i)))
    }

    /// Light up the toolbar control under the pointer or keyboard.
    pub(crate) fn point_at(&mut self, tool: Option<(usize, usize)>) {
        if tool == self.tool {
            return;
        }
        for (b, i) in [self.tool, tool].into_iter().flatten() {
            self.mark(self.tool_rect(b, i));
        }
        self.tool = tool;
        self.status.cells[1] = self.message();
        self.mark(self.cell_rect(1));
    }

    pub(crate) fn bar_key(&mut self, key: u32) -> Result<()> {
        let (b, i) = self.tool.unwrap_or((0, 0));
        let stops: Vec<_> = Self::tools().filter(|t| !matches!(t.2, Tool::Gap)).map(|t| (t.0, t.1)).collect();
        let at = stops.iter().position(|s| *s == (b, i)).unwrap_or(0);
        match key {
            form::LEFT => self.point_at(stops.get((at + stops.len() - 1) % stops.len()).copied()),
            form::RIGHT | form::TAB => self.point_at(stops.get((at + 1) % stops.len()).copied()),
            form::UP => self.point_at(Some((0, 0))),
            form::DOWN => self.point_at(Some((1, 0))),
            form::ENTER | form::PAD_ENTER | 0x20 => return self.press_tool(b, i),
            _ => {
                self.on_bar = false;
                self.point_at(None);
            }
        }
        Ok(())
    }

    fn press_tool(&mut self, bar: usize, index: usize) -> Result<()> {
        self.on_bar = false;
        match &BARS[bar][index] {
            Tool::Button { act, .. } | Tool::Combo { act, .. } => self.act(act),
            Tool::Gap => Ok(()),
        }
    }

    // ---- Toolbar lists ----

    pub(crate) fn drop(&mut self, name: &str) {
        let Some((at, tool)) = self.find_tool(name) else { return };
        let names = |table: &[(&'static str, &'static str)]| table.iter().map(|t| t.0.to_owned()).collect::<Vec<_>>();
        let style = self.style();
        if matches!(name, "fillList" | "colorList") {
            return self.drop_colors(name == "fillList", at, tool);
        }
        let (act, items, now) = match name {
            "zoomList" => {
                let zoom = self.sheet().map_or(100, |sh| sh.zoom);
                ("zoom", ["200%", "150%", "125%", "100%", "75%", "50%"].map(str::to_owned).to_vec(), format!("{zoom}%"))
            }
            "fontList" => ("font", dialogs::fonts(&style.font.name), style.font.name.to_string()),
            "sizeList" => ("size", SIZES.map(str::to_owned).to_vec(), form::number(f64::from(style.font.size))),
            _ => ("border", names(&BORDERS), String::new()),
        };
        let sel = items.iter().position(|i| *i == now);
        let below = R { w: tool.w.max(130), ..tool };
        let below = R { x: below.x.min(self.c.w - below.w).max(0), ..below };
        let list = List::drop(items, act == "border", sel, below, self.c.bounds());
        self.mark(list.r);
        self.tool = Some(at);
        self.popup = Some(Popup::List { act, list });
    }

    fn drop_colors(&mut self, fill: bool, at: (usize, usize), tool: R) {
        let Some(d) = self.s.active() else { return };
        let style = self.style();
        let (act, none, now) = if fill {
            ("fill", "No Fill", dialogs::fill_text(&d.wb, &style.fill))
        } else {
            ("color", "Automatic", dialogs::color_text(&d.wb, style.font.color, "Automatic"))
        };
        let picker = Picker::new(none, &now, tool, self.c.bounds());
        self.mark(picker.r);
        self.tool = Some(at);
        self.popup = Some(Popup::Colors { act, picker });
    }

    /// Go on after the palette of a toolbar button was used. `before` is where it was.
    fn color_picked(&mut self, act: &str, picked: Picked, before: R) -> Result<()> {
        match picked {
            Picked::Color(color) => self.choose(act, &color),
            Picked::Cancel => {
                self.close_popup();
                self.on_bar = false;
                Ok(())
            }
            Picked::Nothing => {
                let now = self.popup.as_ref().map_or(before, Popup::area);
                self.mark(before.join(now));
                Ok(())
            }
        }
    }

    pub(crate) fn popup_release(&mut self, x: i32, y: i32) -> Result<()> {
        let Some(Popup::Colors { act, picker }) = &mut self.popup else { return Ok(()) };
        let (act, before) = (*act, picker.r);
        let picked = picker.release(x, y);
        self.color_picked(act, picked, before)
    }

    /// The statistics of the status bar.
    pub(crate) fn total_list(&mut self) {
        let items = TOTALS.map(|t| t.0.to_owned()).to_vec();
        let sel = TOTALS.iter().position(|t| t.1 == self.total);
        let list = List::drop(items, true, sel, self.cell_rect(2), self.c.bounds());
        self.mark(list.r);
        self.popup = Some(Popup::List { act: "total", list });
    }

    /// Apply the item chosen in a list.
    fn choose(&mut self, act: &str, value: &str) -> Result<()> {
        self.close_popup();
        self.on_bar = false;
        self.touched = true;
        match act {
            "zoom" => self.command("view.zoom", json!({"percent": value.trim_end_matches('%').parse::<u32>().unwrap_or(100)})),
            "font" => self.command("home.fontName", json!({"name": value})),
            "size" => self.command("home.fontSize", json!({"size": value.parse::<f64>().unwrap_or(10.0)})),
            "border" => self.command("home.borders", json!({"preset": value_of(&BORDERS, value)})),
            "fill" => self.command("home.fillColor", json!({"color": colors::param(value)})),
            "color" => self.command("home.fontColor", json!({"color": colors::param(value)})),
            "total" => {
                self.total = value_of(&TOTALS, value).unwrap_or("sum");
                self.shown.version.0 = 0;
                Ok(())
            }
            "filter" => {
                self.choose_filter(value);
                Ok(())
            }
            _ => self.command("cell.set", json!({"input": value})),
        }
    }

    // ---- Menus ----

    fn entries(&self, items: &[Item]) -> Vec<Entry> {
        let manual = self.s.active().is_some_and(|d| d.wb.calc.mode == CalcMode::Manual);
        let gray = |act: &str| match act {
            "edit.undo" => self.s.active().is_none_or(|d| d.undo.is_empty()),
            "edit.redo" => self.s.active().is_none_or(|d| d.redo.is_empty()),
            "ui:protect" => self.sheet().is_some_and(Sheet::is_protected),
            "ui:unprotect" => self.sheet().is_some_and(|sh| !sh.is_protected()),
            "data.clearFilter" => self.sheet().is_some_and(|sh| sh.autofilter.is_none()),
            "ui:unhideSheet" => self.s.active().is_some_and(|d| d.wb.sheets.iter().all(|s| s.visibility == Visibility::Visible)),
            "ui:shapeText" => self.object.is_some_and(|o| o.kind.name() != "shape"),
            _ => false,
        };
        items
            .iter()
            .map(|i| Entry {
                label: tr(i.label).to_owned(),
                keys: i.keys,
                act: i.act.to_owned(),
                gray: gray(i.act),
                ticked: self.sheet().is_some_and(|sh| ticked(sh, manual, self.breaks, i.act)),
            })
            .collect()
    }

    fn title_rect(&self, index: usize) -> R {
        let mut x = 4;
        for (i, m) in MENUS.iter().enumerate() {
            let w = self.c.width(&tr(m.title).replace('&', ""), false) + 14;
            if i == index {
                return R::new(x, 1, w, MENU_H - 2);
            }
            x += w;
        }
        R::default()
    }

    pub(crate) fn open_menu(&mut self, index: usize) {
        self.close_popup();
        let mut entries = self.entries(MENUS[index].items);
        if entries.is_empty() {
            let active = self.s.active_index();
            for (n, d) in self.s.documents().iter().enumerate().take(9) {
                let star = if d.is_dirty() { " *" } else { "" };
                let label = format!("&{} {}{star}", n + 1, d.display_title());
                entries.push(Entry { label, keys: "", act: format!("ui:window{n}"), gray: false, ticked: n == active });
            }
        }
        let title = self.title_rect(index);
        self.show_menu(Some(index), entries, title.x, title.bottom());
        self.mark(title);
    }

    pub(crate) fn context(&mut self, x: i32, y: i32) {
        self.show_menu(None, self.entries(menu::CONTEXT), x, y);
    }

    pub(crate) fn tab_menu(&mut self, x: i32, y: i32) {
        self.show_menu(None, self.entries(menu::TABS), x, y);
    }

    pub(crate) fn object_menu(&mut self, o: ObjRef, x: i32, y: i32) {
        self.show_menu(None, self.entries(if o.kind.name() == "chart" { menu::CHART } else { menu::OBJECT }), x, y);
    }

    fn show_menu(&mut self, index: Option<usize>, entries: Vec<Entry>, x: i32, y: i32) {
        let mut w = 120;
        for e in &entries {
            w = w.max(self.c.width(&e.label, false) + self.c.width(e.keys, false) + 64);
        }
        let h = entries.iter().map(entry_h).sum::<i32>() + 6;
        let r = R::new(x.min(self.c.w - w).max(0), y.min(self.c.h - h).max(0), w, h);
        self.mark(r);
        let sel = step(&entries, None, false);
        self.popup = Some(Popup::Menu { index, entries, sel, r });
    }

    pub(crate) fn close_popup(&mut self) {
        let Some(popup) = self.popup.take() else { return };
        self.mark(popup.area());
        if let Popup::Menu { index: Some(i), .. } = popup {
            self.mark(self.title_rect(i));
        }
        self.point_at(None);
    }

    fn pick(&mut self, i: usize) -> Result<()> {
        let Some(Popup::Menu { entries, .. }) = &self.popup else { return Ok(()) };
        let Some(e) = entries.get(i).filter(|e| !e.label.is_empty() && !e.gray) else { return Ok(()) };
        let act = e.act.clone();
        if let Some(n) = act.strip_prefix("ui:window").and_then(|n| n.parse().ok()) {
            self.close_popup();
            if self.commit() {
                self.s.set_active(n);
                self.arrange();
            }
            return Ok(());
        }
        self.act(&act)
    }

    pub(crate) fn popup_key(&mut self, key: u32, typed: Option<char>) -> Result<()> {
        if matches!(key, form::ESCAPE | 0xffc7) {
            self.close_popup();
            self.on_bar = false;
            return Ok(());
        }
        let enter = matches!(key, form::ENTER | form::PAD_ENTER);
        let Some(popup) = &mut self.popup else { return Ok(()) };
        let area = popup.area();
        match popup {
            Popup::Colors { act, picker } => {
                let (act, picked) = (*act, picker.key(typed.map_or(key, u32::from)));
                return self.color_picked(act, picked, area);
            }
            Popup::List { act, list } => {
                if enter {
                    let (act, item) = (*act, list.sel.and_then(|i| list.items.get(i)).cloned());
                    return match item {
                        Some(item) => self.choose(act, &item),
                        None => Ok(()),
                    };
                }
                if !list.step(key) {
                    typed.into_iter().for_each(|c| list.jump(c));
                }
            }
            Popup::Menu { index, entries, sel, .. } => match (key, *index) {
                (form::UP, _) => *sel = step(entries, *sel, true),
                (form::DOWN, _) => *sel = step(entries, *sel, false),
                (form::LEFT, Some(i)) => self.open_menu((i + MENUS.len() - 1) % MENUS.len()),
                (form::RIGHT, Some(i)) => self.open_menu((i + 1) % MENUS.len()),
                _ => {
                    let hit = if enter { *sel } else { typed.and_then(|c| menu::access(entries.iter().map(|e| e.label.as_str()), c)) };
                    if let Some(i) = hit {
                        return self.pick(i);
                    }
                }
            },
        }
        self.mark(area);
        Ok(())
    }

    fn entry_at(&self, x: i32, y: i32) -> Option<usize> {
        let Some(Popup::Menu { entries, r, .. }) = &self.popup else { return None };
        let mut top = r.y + 3;
        entries.iter().position(|e| {
            let row = R::new(r.x, top, r.w, entry_h(e));
            top += row.h;
            !e.label.is_empty() && row.has(x, y)
        })
    }

    pub(crate) fn popup_press(&mut self, x: i32, y: i32) -> Result<()> {
        if let Some(i) = self.entry_at(x, y) {
            return self.pick(i);
        }
        match &mut self.popup {
            Some(Popup::Colors { act, picker }) => {
                let (act, before) = (*act, picker.r);
                let picked = picker.press(x, y);
                self.color_picked(act, picked, before)
            }
            Some(Popup::List { act, list }) if list.r.has(x, y) => {
                let (act, r) = (*act, list.r);
                let item = list.at(x, y).and_then(|i| list.items.get(i)).cloned();
                self.mark(r);
                match item {
                    Some(item) => self.choose(act, &item),
                    None => Ok(()),
                }
            }
            Some(Popup::Menu { r, .. }) if r.has(x, y) => Ok(()),
            Some(Popup::Menu { index, .. }) => {
                let from = *index;
                self.close_popup();
                if let Some(i) = (0..MENUS.len()).find(|i| self.title_rect(*i).has(x, y))
                    && Some(i) != from
                {
                    self.open_menu(i);
                }
                Ok(())
            }
            _ => {
                self.close_popup();
                Ok(())
            }
        }
    }

    pub(crate) fn popup_motion(&mut self, x: i32, y: i32, dragged: bool) {
        if let Some(Popup::Colors { picker, .. }) = &mut self.popup {
            if picker.motion(x, y, dragged) {
                let r = picker.r;
                self.mark(r);
            }
            return;
        }
        let hit = self.entry_at(x, y);
        let over = if y < MENU_H { (0..MENUS.len()).find(|i| self.title_rect(*i).has(x, y)) } else { None };
        let Some(Popup::Menu { index, sel, r, .. }) = &mut self.popup else { return };
        let (now, area) = (*index, *r);
        if hit.is_some() && hit != *sel {
            *sel = hit;
            self.mark(area);
        }
        if let (Some(i), Some(now)) = (over, now)
            && i != now
        {
            self.open_menu(i);
        }
    }

    // ---- Pointer on the bars ----

    pub(crate) fn click_chrome(&mut self, x: i32, y: i32, double: bool) -> Result<()> {
        if let Some(i) = (0..MENUS.len()).find(|i| self.title_rect(*i).has(x, y)) {
            self.open_menu(i);
            return Ok(());
        }
        if let Some((b, i)) = self.tool_at(x, y) {
            return self.press_tool(b, i);
        }
        if self.formula_rect().has(x, y) {
            return self.click_formula(x, y);
        }
        if self.tab_strip().has(x, y) {
            return self.click_tabs(x, y, double);
        }
        for down in [true, false] {
            let bar = self.scroll_bar(down);
            if !bar.has(x, y) {
                continue;
            }
            let (track, thumb) = self.thumb(down);
            let (at, from, to) = if down { (y, thumb.y, thumb.bottom()) } else { (x, thumb.x, thumb.right()) };
            if thumb.has(x, y) {
                self.drag = Some(if down { Drag::Down(at - from) } else { Drag::Across(at - from) });
                return Ok(());
            }
            let axis = if down { &self.grid.rows } else { &self.grid.cols };
            let by = if track.has(x, y) { i64::from(axis.page()) } else { 1 };
            let by = if at >= to { by } else { -by };
            if down { self.scroll(by, 0) } else { self.scroll(0, by) }
        }
        Ok(())
    }

    fn click_formula(&mut self, x: i32, y: i32) -> Result<()> {
        if self.name_box().has(x, y) {
            return self.act("ui:goto");
        }
        if self.formula_button(2).has(x, y) {
            return self.act("ui:function");
        }
        if self.edit.is_some() {
            if self.formula_button(0).has(x, y) {
                self.cancel_edit();
                return Ok(());
            }
            if self.formula_button(1).has(x, y) {
                self.commit();
                return Ok(());
            }
        }
        if self.bar_text().has(x, y) {
            if self.edit.is_none() {
                self.start_edit(None, false);
            }
            if let Some(edit) = &mut self.edit {
                edit.in_bar = true;
                self.drag = Some(Drag::Text(true));
                // The press puts the caret down; a drag marks from there.
                self.press_text(x, y);
            }
        }
        Ok(())
    }

    fn click_tabs(&mut self, x: i32, y: i32, double: bool) -> Result<()> {
        let strip = self.tab_strip();
        if x < strip.x + 2 * SCROLL {
            let n = self.s.active().map_or(1, |d| d.wb.sheets.len());
            self.first_tab = if x < strip.x + SCROLL { self.first_tab.saturating_sub(1) } else { (self.first_tab + 1).min(n - 1) };
            return Ok(());
        }
        let Some(i) = self.tab_at(x, y) else { return Ok(()) };
        // While a formula wants a reference, another sheet can be looked at for one.
        if !self.edit.as_ref().is_some_and(Edit::wants_reference) && !self.commit() {
            return Ok(());
        }
        self.command("sheet.activate", json!({"sheet": i}))?;
        if double { self.act("ui:renameSheet") } else { Ok(()) }
    }

    pub(crate) fn tab_at(&self, x: i32, y: i32) -> Option<usize> {
        self.status.tabs.iter().find(|t| t.2.has(x, y)).map(|t| t.0)
    }

    // ---- Scroll bars ----

    fn scroll_bar(&self, down: bool) -> R {
        let area = self.grid_area();
        if down {
            R::new(area.right(), area.y, SCROLL, area.h)
        } else {
            let x = self.tab_strip().right();
            R::new(x, area.bottom(), self.c.w - x, TAB_H)
        }
    }

    /// Lines the scroll bar spans: those in use, and at least a page past what shows.
    fn reach(&self, down: bool) -> i64 {
        let used = self.sheet().and_then(Sheet::used_range).map(|r| if down { r.end.row } else { r.end.col }).unwrap_or(0);
        let (axis, max) = if down { (&self.grid.rows, MAX_ROWS) } else { (&self.grid.cols, MAX_COLS) };
        i64::from((used + 1).max(axis.first + 2 * axis.page()).min(max))
    }

    /// A scroll bar's track, without its arrows, and its thumb.
    fn thumb(&self, down: bool) -> (R, R) {
        let bar = self.scroll_bar(down);
        let axis = if down { &self.grid.rows } else { &self.grid.cols };
        let track =
            if down { R::new(bar.x, bar.y + SCROLL, bar.w, bar.h - 2 * SCROLL) } else { R::new(bar.x + SCROLL, bar.y, bar.w - 2 * SCROLL, bar.h) };
        let room = if down { track.h } else { track.w }.max(1);
        let (page, reach) = (i64::from(axis.page()), self.reach(down).max(1));
        let size = ((i64::from(room) * page / reach) as i32).clamp(20.min(room), room);
        let at = (i64::from(room - size) * i64::from(axis.first) / (reach - page).max(1)) as i32;
        let at = at.min(room - size);
        (track, if down { R::new(track.x, track.y + at, track.w, size) } else { R::new(track.x + at, track.y, size, track.h) })
    }

    /// Scroll so that the thumb starts at a window position.
    pub(crate) fn scroll_to(&mut self, pos: i32, down: bool) {
        let (track, thumb) = self.thumb(down);
        let (from, room) = if down { (track.y, track.h - thumb.h) } else { (track.x, track.w - thumb.w) };
        let axis = if down { &self.grid.rows } else { &self.grid.cols };
        let most = self.reach(down) - i64::from(axis.page());
        let to = i64::from((pos - from).clamp(0, room.max(0))) * most / i64::from(room.max(1));
        let by = to - i64::from(axis.first);
        if down { self.scroll(by, 0) } else { self.scroll(0, by) }
    }

    // ---- Keeping up with the session ----

    /// Bring the window's picture up to date after a batch of events.
    pub(crate) fn sync(&mut self) -> Result<()> {
        if !std::mem::take(&mut self.touched) {
            return Ok(());
        }
        let area = self.grid_area();
        let Some(d) = self.s.active() else { return Ok(()) };
        let Some(sh) = d.wb.active() else { return Ok(()) };
        let sheet = (d.uid, sh.uid.get());
        let version = (d.revision, Arc::as_ptr(&d.wb) as usize);
        let new_sheet = sheet != self.shown.sheet;
        let changed = new_sheet || version != self.shown.version;
        if new_sheet {
            let top = sh.view_top_left;
            (self.grid.rows.first, self.grid.cols.first) = self.places.get(&sheet).copied().unwrap_or((top.row, top.col));
        }
        if changed {
            self.grid.fit(sh, area);
        }
        if std::mem::take(&mut self.follow) {
            let r = d.selection.current();
            let mut to = self.edit.as_ref().map_or_else(|| if r.is_single() { d.selection.active } else { d.selection.moving_end() }, |e| e.cell);
            if r.is_full_cols() {
                to.row = self.grid.rows.first;
            }
            if r.is_full_rows() {
                to.col = self.grid.cols.first;
            }
            if self.grid.reveal(to) {
                self.grid.fit(sh, area);
                self.places.insert(sheet, (self.grid.rows.first, self.grid.cols.first));
                self.mark(area);
            }
        }
        if new_sheet {
            self.object = None;
            self.shown.object = None;
        }
        (self.shown.sheet, self.shown.version) = (sheet, version);
        self.sync_cells(changed);
        self.sync_bars(changed)
    }

    /// Mark the parts of the grid that look different now.
    fn sync_cells(&mut self, changed: bool) {
        let Some(d) = self.s.active() else { return };
        self.object = self.object.filter(|o| d.wb.active().is_some_and(|sh| sh.object_anchor(*o).is_some()));
        let si = d.sheet_index();
        let refs = self.edit.as_ref().filter(|e| e.sheet == si).map(|e| e.ranges().into_iter().zip(paint::REFS.into_iter().cycle()).collect());
        let clip = self.s.clipboard.as_ref().filter(|c| c.doc_uid == d.uid && c.sheet == si);
        let copied = clip.map(|c| if c.areas.is_empty() { vec![c.selected] } else { c.areas.clone() }).unwrap_or_default();
        let object = self.object.and_then(|o| self.object_place(o).map(|r| (o, r)));
        let object = match (self.drag, object) {
            (Some(Drag::Object(o, from, r, side)), Some(_)) => Some((o, dragged(r, (self.pointer.0 - from.0, self.pointer.1 - from.1), side))),
            (_, object) => object,
        };
        let new = Shown {
            sheet: self.shown.sheet,
            version: self.shown.version,
            sel: d.selection.clone(),
            refs: refs.unwrap_or_else(|| self.picked.iter().filter(|_| self.form.is_some()).map(|r| (*r, paint::REFS[0])).collect()),
            copied,
            object,
            edit: self.edit_box(),
        };
        let old = std::mem::replace(&mut self.shown, new);
        if changed {
            return self.mark(self.grid.area);
        }
        let new = &self.shown;
        let mut marks: Vec<R> = Vec::new();
        let around = |r: &RangeRef| paint::frame(self.grid.place(*r)).inset(-4);
        if old.sel != new.sel {
            for r in old
                .sel
                .ranges
                .iter()
                .chain(&new.sel.ranges)
                .filter(|r| !(old.sel.ranges.contains(r) && new.sel.ranges.contains(r) && old.sel.active == new.sel.active))
            {
                let p = around(r);
                let area = self.grid.area;
                marks.extend([p, R::new(p.x, area.y, p.w, self.grid.rows.start - area.y), R::new(area.x, p.y, self.grid.cols.start - area.x, p.h)]);
            }
        }
        if old.refs != new.refs {
            marks.extend(old.refs.iter().chain(&new.refs).map(|r| around(&r.0)));
        }
        if old.copied != new.copied {
            marks.extend(old.copied.iter().chain(&new.copied).map(around));
        }
        if old.object != new.object {
            marks.extend(old.object.iter().chain(&new.object).map(|o| o.1.inset(-4)));
        }
        marks.push(old.edit);
        marks.push(new.edit);
        if self.edit.is_none() {
            marks.extend(self.list_button());
        }
        for r in marks {
            self.mark(r.cut(self.grid.area));
        }
        // What a drag would do is drawn over everything.
        if matches!(self.drag, Some(Drag::Fill(..) | Drag::Move(..) | Drag::ColEdge(..) | Drag::RowEdge(..))) || std::mem::take(&mut self.guided) {
            self.guided = self.drag.is_some();
            self.mark(self.grid.area);
        }
    }

    fn style(&self) -> Style {
        let d = self.s.active();
        d.and_then(|d| d.wb.active().map(|sh| d.wb.styles.get(sh.style_id(d.selection.active)).clone())).unwrap_or_default()
    }

    fn sync_bars(&mut self, changed: bool) -> Result<()> {
        let faces = self.new_faces();
        for (b, i, _) in Self::tools() {
            if self.faces.get(b).and_then(|f| f.get(i)) != faces.get(b).and_then(|f| f.get(i)) {
                self.mark(self.tool_rect(b, i));
            }
        }
        self.faces = faces;
        self.sync_status(changed);
        let star = if self.s.active().is_some_and(gridcraft_engine::DocState::is_dirty) { "*" } else { "" };
        let title = format!("{}{star} - {TITLE}", self.name());
        self.win.set_title(&title)
    }

    fn new_faces(&self) -> Vec<Vec<Face>> {
        let style = self.style();
        let d = self.s.active();
        let zoom = self.sheet().map_or(100, |sh| sh.zoom);
        let merged = self.sheet().zip(d).is_some_and(|(sh, d)| sh.merge_at(d.selection.active).is_some());
        let face = |tool: &Tool| match tool {
            Tool::Gap => Face::default(),
            Tool::Combo { act, .. } => {
                let text = match *act {
                    "ui:zoomList" => format!("{zoom}%"),
                    "ui:fontList" => style.font.name.to_string(),
                    _ => form::number(f64::from(style.font.size)),
                };
                Face { text, ..Face::default() }
            }
            Tool::Button { act, .. } => {
                let down = match *act {
                    "home.bold" => style.font.bold,
                    "home.italic" => style.font.italic,
                    "home.underline" => style.font.underline != Underline::None,
                    "home.alignLeft" => style.align.h == HAlign::Left,
                    "home.alignCenter" => style.align.h == HAlign::Center,
                    "home.alignRight" => style.align.h == HAlign::Right,
                    "home.mergeCenter" => merged,
                    "ui:painter" => self.s.format_painter.is_some(),
                    _ => false,
                };
                let gray = match *act {
                    "edit.undo" => d.is_none_or(|d| d.undo.is_empty()),
                    "edit.redo" => d.is_none_or(|d| d.redo.is_empty()),
                    _ => false,
                };
                Face { text: String::new(), down, gray }
            }
        };
        BARS.iter().map(|bar| bar.iter().map(face).collect()).collect()
    }

    /// The tip of the control under the pointer, the arguments of the function being typed, or the last message.
    fn message(&self) -> String {
        let tip = self.tool.and_then(|(b, i)| match &BARS[b][i] {
            Tool::Button { tip, .. } | Tool::Combo { tip, .. } => Some(tr(tip).to_owned()),
            Tool::Gap => None,
        });
        tip.unwrap_or_else(|| if self.notice.is_empty() && self.edit.is_some() { self.hint.1.clone() } else { self.notice.clone() })
    }

    fn sync_status(&mut self, changed: bool) {
        self.offer_names();
        let function = self.edit.as_ref().and_then(Edit::function).unwrap_or_default();
        if function != self.hint.0 {
            let text = dialogs::describe_function(&mut self.s, &function).map(|f| f.0).unwrap_or_default();
            self.hint = (function, text);
        }
        let mode = match &self.edit {
            None => "Ready",
            Some(e) if e.point.is_some() => "Point",
            Some(e) if e.typed => "Enter",
            Some(_) => "Edit",
        };
        // Adding up many cells takes a while, so only when they or the selection changed.
        let total = if changed || self.summed != self.shown.sel { self.sum_up() } else { self.status.cells[2].clone() };
        let next = Status {
            cells: [tr(mode).to_owned(), self.message(), total, if self.end_mode { "END".to_owned() } else { String::new() }],
            bar: self.new_bar(),
            tabs: self.new_tabs(),
            thumbs: [self.thumb(true).1, self.thumb(false).1],
        };
        let old = std::mem::replace(&mut self.status, next);
        let now = &self.status;
        let mut marks: Vec<R> = (0..CELLS.len()).filter(|i| old.cells[*i] != now.cells[*i]).map(|i| self.cell_rect(i)).collect();
        if old.bar.0 != now.bar.0 {
            marks.push(self.name_box());
        }
        if (&old.bar.1, old.bar.2) != (&now.bar.1, now.bar.2) {
            marks.push(self.bar_text());
        }
        if old.bar.2.is_some() != now.bar.2.is_some() {
            marks.extend([self.formula_button(0), self.formula_button(1)]);
        }
        if old.tabs != now.tabs {
            marks.push(self.tab_strip());
        }
        marks.extend([true, false].iter().zip(0..).filter(|(_, i)| old.thumbs[*i] != now.thumbs[*i]).map(|(down, _)| self.scroll_bar(*down)));
        marks.into_iter().for_each(|r| self.mark(r));
    }

    fn sum_up(&mut self) -> String {
        self.summed = self.shown.sel.clone();
        let Some(d) = self.s.active().filter(|d| !d.selection.is_single_cell()) else { return String::new() };
        let Some(sh) = d.wb.active() else { return String::new() };
        let s = display::stats(sh, &d.selection.ranges);
        let value = match self.total {
            "count" => s.count as f64,
            "numbers" => s.numeric as f64,
            _ if s.numeric == 0 => return String::new(),
            "average" => s.sum / s.numeric as f64,
            "max" => s.max,
            "min" => s.min,
            _ => s.sum,
        };
        let name = TOTALS.iter().find(|t| t.1 == self.total).map_or("", |t| t.0);
        // A total looks like the numbers it adds up.
        let code = match self.total {
            "count" | "numbers" => "General",
            _ => d.wb.styles.get(sh.style_id(d.selection.active)).num_fmt.as_str(),
        };
        format!("{}={}", tr(name), display::value_text_as(&d.wb, &Value::Number(value), code).trim())
    }

    fn new_bar(&self) -> (String, String, Option<(usize, usize)>) {
        let Some(d) = self.s.active() else { return Default::default() };
        let size = d.selection.current();
        let name = if matches!(self.drag, Some(Drag::Cells(_))) && !size.is_single() {
            format!("{} x {}", size.height(), size.width())
        } else {
            let named = d.wb.names.iter().find(|n| !n.hidden && d.wb.active().is_some_and(|sh| refers_to(&n.formula, &sh.name, size)));
            named.map_or_else(|| self.edit.as_ref().map_or(d.selection.active, |e| e.cell).a1(), |n| n.name.clone())
        };
        match &self.edit {
            Some(e) => (name, e.text(), Some((e.caret, e.mark))),
            None => {
                let si = d.sheet_index();
                let text =
                    d.wb.sheet(si)
                        .filter(|sh| !display::formula_hidden(&d.wb, sh, d.selection.active))
                        .map(|sh| dialogs::cell_input(&d.wb, si, sh, d.selection.active));
                (name, text.unwrap_or_default(), None)
            }
        }
    }

    /// Index, name, place and state of each sheet tab that fits.
    fn new_tabs(&self) -> Vec<(usize, String, R, bool)> {
        let Some(d) = self.s.active() else { return Vec::new() };
        let strip = self.tab_strip();
        let mut x = strip.x + 2 * SCROLL + 4;
        let mut out = Vec::new();
        for (i, sh) in d.wb.sheets.iter().enumerate().skip(self.first_tab).filter(|(_, s)| s.visibility == Visibility::Visible) {
            let on = i == d.sheet_index();
            let w = self.c.width(&sh.name, on) + 20;
            if x + w > strip.right() - 4 {
                break;
            }
            out.push((i, sh.name.clone(), R::new(x, strip.y, w, strip.h), on));
            x += w - 5;
        }
        out
    }

    // ---- Painting ----

    pub(crate) fn paint(&mut self) -> Result<()> {
        // Marks were joined one at a time, so earlier ones may overlap by now.
        let mut damage: Vec<R> = Vec::new();
        for r in std::mem::take(&mut self.damage) {
            match damage.iter_mut().find(|d| !d.cut(r).empty()) {
                Some(d) => *d = d.join(r),
                None => damage.push(r),
            }
        }
        let exposed = std::mem::take(&mut self.exposed);
        for r in damage {
            let before = if exposed || r.h < 4 * BAND { Vec::new() } else { bands(&self.c, r) };
            self.c.clip(r);
            self.draw(r);
            if before.is_empty() {
                self.win.put(&self.c, r)?;
                continue;
            }
            // Sending a picture costs more than drawing it, so only send the strips that changed.
            let after = bands(&self.c, r);
            let mut from = None;
            for i in 0..=after.len() {
                let changed = i < after.len() && before[i] != after[i];
                match (changed, from) {
                    (true, None) => from = Some(i as i32),
                    (false, Some(first)) => {
                        let y = r.y + first * BAND;
                        self.win.put(&self.c, R::new(r.x, y, r.w, (i as i32 - first) * BAND).cut(r))?;
                        from = None;
                    }
                    _ => {}
                }
            }
        }
        use x11rb::connection::Connection;
        self.win.conn.flush()?;
        Ok(())
    }

    fn draw(&mut self, r: R) {
        let touches = |a: R| !a.cut(r).empty();
        if touches(R::new(0, 0, self.c.w, self.top())) {
            self.draw_bars();
        }
        if touches(self.formula_rect()) {
            self.draw_formula();
        }
        if touches(self.grid.area) {
            self.draw_cells();
        }
        for down in [true, false] {
            if touches(self.scroll_bar(down)) {
                self.draw_scroll(down);
            }
        }
        if touches(self.tab_strip()) {
            self.draw_tabs();
        }
        if touches(self.status_rect()) {
            self.draw_status();
        }
        if let Some((at, note)) = self.note.filter(|n| touches(n.1)) {
            let lines = self.note_lines(at);
            self.c.fill(note, 0xffffe1);
            self.c.edge(note, INK, INK);
            for (line, y) in lines.iter().zip((note.y + 4..).step_by(LINE_H as usize)) {
                self.c.text(note.x + 6, y, line, INK);
            }
        }
        if let Some(form) = self.form.as_mut().filter(|f| touches(f.extent())) {
            form.draw(&mut self.c);
        }
        if let Some(files) = self.files.as_mut().filter(|f| touches(f.r)) {
            files.draw(&mut self.c);
        }
        if self.suggest.open() && touches(self.suggest.r) {
            self.suggest.draw(&mut self.c);
        }
        match &mut self.popup {
            Some(Popup::Colors { picker, .. }) if touches(picker.r) => picker.draw(&mut self.c),
            Some(Popup::List { list, .. }) if touches(list.r) => list.draw(&mut self.c),
            Some(Popup::Menu { entries, sel, r, .. }) if touches(*r) => draw_menu(&mut self.c, entries, *sel, *r),
            _ => {}
        }
    }

    fn draw_cells(&mut self) {
        self.find_pages();
        let Some(d) = self.s.active() else { return };
        let si = d.sheet_index();
        let Some(sh) = d.wb.sheet(si) else { return };
        let target = match self.drag {
            Some(Drag::Fill(from, to)) if from != to => Some(to),
            Some(Drag::Move(from, _, to)) if from != to => Some(to),
            _ => None,
        };
        let arrows = self.traces.of((self.shown.sheet, d.revision));
        let scene = Scene { wb: &d.wb, si, sh, sel: &d.selection, copied: self.shown.copied.clone(), refs: self.shown.refs.clone(), target, arrows };
        self.grid.draw(&mut self.c, &scene, self.edit.is_none() && self.object.is_none());
        self.objects.draw(&mut self.c, &self.grid, &d.wb, si, self.shown.object);
        if self.breaks {
            let old = self.c.clip(self.c.clipped(self.grid.cells()));
            draw_pages(&mut self.c, &self.grid, &self.pages);
            self.c.clip(old);
        }
        if let Some(b) = self.list_button() {
            self.c.raised(b);
            self.c.arrow(b.x + b.w / 2, b.y + b.h / 2, 1, INK);
        }
        match self.drag {
            Some(Drag::ColEdge(..)) => self.c.dashed(R::new(self.pointer.0, self.grid.area.y, 1, self.grid.area.h), INK),
            Some(Drag::RowEdge(..)) => self.c.dashed(R::new(self.grid.area.x, self.pointer.1, self.grid.area.w, 1), INK),
            _ => {}
        }
        self.draw_edit();
    }

    /// The text being typed over its cell.
    fn draw_edit(&mut self) {
        let r = self.shown.edit;
        let Some(edit) = self.edit.as_ref().filter(|_| !r.empty()) else { return };
        let face = self.edit_face();
        let room = (self.grid.area.right() - self.grid.cell(edit.cell).x - 6).max(60);
        let text = edit.text();
        let lines = rows(&text, face, room);
        let line = self.edit_line(face);
        // A tall text keeps the row with the caret in sight.
        let shown = ((r.h - 1) / line).max(1) as usize;
        let first = (row_of(&lines, edit.caret) + 1).saturating_sub(shown);
        let caret = (edit.caret, edit.mark, !edit.in_bar);
        self.c.fill(r, LIGHT);
        self.c.frame(r, 1, INK);
        let inner = R::new(r.x + 3, r.y + 1, r.w - 4, r.h - 2);
        draw_text(&mut self.c, inner, &text, &lines[first..], (face, line), caret);
    }

    fn draw_formula(&mut self) {
        let bar = self.formula_rect();
        self.c.fill(bar, FACE);
        let (name, text, caret) = self.status.bar.clone();
        let b = self.name_box();
        self.c.sunken(b, LIGHT);
        self.c.text_in(R::new(b.x + 5, b.y, b.w - 8, b.h), &name, INK);
        let editing = caret.is_some();
        for (i, icon) in [&icons::CANCEL, &icons::ENTER, &icons::FUNCTION].into_iter().enumerate() {
            let r = self.formula_button(i as i32);
            self.c.icon(r.x + 3, r.y + 2, icon, false, i < 2 && !editing);
        }
        let b = self.bar_text();
        self.c.sunken(b, LIGHT);
        let lines = rows(&text, UI, b.w - 8);
        let first = self.bar_row(&lines);
        let (caret, mark) = caret.unwrap_or((usize::MAX, usize::MAX));
        let on = editing && self.edit.as_ref().is_some_and(|e| e.in_bar);
        draw_text(&mut self.c, R::new(b.x + 4, b.y + 3, b.w - 6, b.h - 4), &text, &lines[first..=first], (UI, 15), (caret, mark, on));
    }

    fn draw_bars(&mut self) {
        let w = self.c.w;
        self.c.fill(R::new(0, 0, w, self.top()), FACE);
        let open = match &self.popup {
            Some(Popup::Menu { index, .. }) => *index,
            _ => None,
        };
        for (i, m) in MENUS.iter().enumerate() {
            let r = self.title_rect(i);
            let ink = if open == Some(i) {
                self.c.fill(r, SELECT);
                LIGHT
            } else {
                INK
            };
            self.c.access(r.x + 7, r.y + 1, tr(m.title), ink);
        }
        for b in 0..BARS.len() as i32 {
            self.c.fill(R::new(0, MENU_H + b * BAR_H - 1, w, 1), SHADE);
            self.c.fill(R::new(0, MENU_H + b * BAR_H, w, 1), LIGHT);
        }
        for (b, i, tool) in Self::tools() {
            let r = self.tool_rect(b, i);
            let face = self.faces.get(b).and_then(|f| f.get(i)).cloned().unwrap_or_default();
            draw_tool(&mut self.c, tool, r, &face, self.tool == Some((b, i)));
        }
    }

    fn draw_scroll(&mut self, down: bool) {
        let (track, thumb) = self.thumb(down);
        self.c.fill(self.scroll_bar(down), FACE);
        self.c.fill(track, 0xe8e6e0);
        self.c.raised(thumb);
        let ends = if down {
            [(R::new(track.x, track.y - SCROLL, SCROLL, SCROLL), -1), (R::new(track.x, track.bottom(), SCROLL, SCROLL), 1)]
        } else {
            [(R::new(track.x - SCROLL, track.y, SCROLL, track.h), -2), (R::new(track.right(), track.y, SCROLL, track.h), 2)]
        };
        for (r, dir) in ends {
            self.c.raised(r);
            self.c.arrow(r.x + 7, r.y + 7, dir, INK);
        }
    }

    fn draw_tabs(&mut self) {
        let strip = self.tab_strip();
        self.c.fill(strip, 0xb8b4ac);
        self.c.fill(R::new(strip.x, strip.y, strip.w, 1), DARK);
        for (i, dir) in [(0, -2), (1, 2)] {
            let r = R::new(strip.x + i * SCROLL, strip.y, SCROLL, strip.h);
            self.c.raised(r);
            self.c.arrow(r.x + 7, r.y + 8, dir, INK);
        }
        let wb = self.s.active().map(|d| d.wb.clone());
        let tint = |i: usize| wb.as_ref().and_then(|wb| wb.sheet(i)?.tab_color.map(|c| paint::color(wb, c, FACE))).unwrap_or(FACE);
        // The sheet in front is drawn last, over its neighbours.
        let (back, front): (Vec<_>, Vec<_>) = self.status.tabs.iter().partition(|t| !t.3);
        for (i, name, r, on) in back.into_iter().chain(front) {
            draw_tab(&mut self.c, *r, name, if *on { LIGHT } else { tint(*i) }, *on);
        }
    }

    fn draw_status(&mut self) {
        let r = self.status_rect();
        self.c.fill(r, FACE);
        self.c.fill(R::new(0, r.y, r.w, 1), LIGHT);
        for (i, text) in self.status.cells.iter().enumerate() {
            let b = self.cell_rect(i);
            if !self.c.clipped(b).empty() {
                self.c.edge(b, SHADE, LIGHT);
                self.c.text_in(R::new(b.x + 5, b.y, b.w - 7, b.h), text, INK);
            }
        }
    }
}

/// Whether a name's reference is exactly this range of the sheet.
fn refers_to(refers: &str, sheet: &str, range: RangeRef) -> bool {
    let plain = refers.trim_start_matches('=').replace('$', "");
    plain.rsplit_once('!').is_some_and(|(s, r)| s.trim_matches('\'').replace("''", "'") == sheet && RangeRef::parse(r) == Some(range))
}

/// A number for each strip of a rectangle that changes with its pixels.
fn bands(c: &Canvas, r: R) -> Vec<u32> {
    let row = |y: i32| {
        let at = (y * c.w + r.x) as usize;
        &c.px[at..at + r.w as usize]
    };
    let strip =
        |top: i32| (top..(top + BAND).min(r.bottom())).flat_map(row).fold(0x811c_9dc5u32, |h, p| (h.rotate_left(5) ^ p).wrapping_mul(0x0100_0193));
    (r.y..r.bottom()).step_by(BAND as usize).map(strip).collect()
}

/// Rows of text being typed, with the marked part and the caret `(caret, mark, shown)`.
fn draw_text(c: &mut Canvas, r: R, text: &str, lines: &[(usize, usize)], (face, line): (Type, i32), (caret, mark, shown): (usize, usize, bool)) {
    let old = c.clip(c.clipped(r));
    let chars: Vec<char> = text.chars().collect();
    let up = fonts().line(face).0;
    let (from, to) = (caret.min(mark), caret.max(mark));
    for (n, (a, b)) in lines.iter().enumerate() {
        let y = r.y + n as i32 * line;
        if y >= r.bottom() {
            break;
        }
        let part = |a: usize, b: usize| chars[a..b].iter().collect::<String>();
        let marked = (from.clamp(*a, *b), to.clamp(*a, *b));
        let mut x = r.x;
        for (s, on) in [(part(*a, marked.0), false), (part(marked.0, marked.1), true), (part(marked.1, *b), false)] {
            let w = fonts().width(face, &s);
            if on {
                c.fill(R::new(x, y, w, line), SELECT);
            }
            c.write((x, y + up), &s, face, if on { LIGHT } else { INK });
            x += w;
        }
        let last = n + 1 == lines.len() || lines[n + 1].0 > caret;
        if shown && caret >= *a && caret <= *b && last {
            let x = r.x + fonts().width(face, &part(*a, caret));
            c.fill(R::new(x, y, 1, line), INK);
        }
    }
    c.clip(old);
}

fn draw_tab(c: &mut Canvas, r: R, name: &str, color: u32, on: bool) {
    for y in 0..r.h - 1 {
        // The sides lean in towards the bottom.
        let lean = y * 6 / r.h;
        let row = R::new(r.x + lean, r.y + y, r.w - 2 * lean, 1);
        c.fill(row, color);
        c.fill(R::new(row.x, row.y, 1, 1), DARK);
        c.fill(R::new(row.right() - 1, row.y, 1, 1), DARK);
    }
    let foot = 6 * (r.h - 1) / r.h;
    c.fill(R::new(r.x + foot, r.bottom() - 1, r.w - 2 * foot, 1), DARK);
    if !on {
        c.fill(R::new(r.x, r.y, r.w, 1), DARK);
    }
    let face = if on { UI_BOLD } else { UI };
    let w = fonts().width(face, name);
    c.write((r.x + (r.w - w) / 2, r.y + 13), name, face, INK);
}

fn draw_tool(c: &mut Canvas, tool: &Tool, r: R, face: &Face, hot: bool) {
    match tool {
        Tool::Gap => {
            c.fill(R::new(r.x + 3, r.y + 3, 1, r.h - 6), SHADE);
            c.fill(R::new(r.x + 4, r.y + 3, 1, r.h - 6), LIGHT);
        }
        Tool::Button { icon, mirror, .. } => {
            if face.down {
                c.fill(r, 0xe8e6e0);
                c.edge(r, SHADE, LIGHT);
            } else if hot {
                c.edge(r, LIGHT, SHADE);
            }
            c.icon(r.x + 4, r.y + 4, icon, *mirror, face.gray);
        }
        Tool::Combo { .. } => {
            let b = R::new(r.x, r.y + 1, r.w - 4, r.h - 2);
            c.sunken(b, LIGHT);
            c.text_in(R::new(b.x + 5, b.y, b.w - 24, b.h), &face.text, INK);
            let arrow = R::new(b.right() - 17, b.y + 2, 15, b.h - 4);
            c.raised(arrow);
            c.arrow(arrow.x + 7, arrow.y + arrow.h / 2, 1, INK);
            if hot {
                c.edge(b, SELECT, SELECT);
            }
        }
    }
}

fn draw_menu(c: &mut Canvas, entries: &[Entry], sel: Option<usize>, r: R) {
    c.raised(r);
    let mut y = r.y + 3;
    for (i, e) in entries.iter().enumerate() {
        let row = R::new(r.x + 3, y, r.w - 6, entry_h(e));
        y += row.h;
        if e.label.is_empty() {
            c.fill(R::new(row.x, row.y + 3, row.w, 1), SHADE);
            c.fill(R::new(row.x, row.y + 4, row.w, 1), LIGHT);
            continue;
        }
        let chosen = sel == Some(i);
        if chosen {
            c.fill(row, SELECT);
        }
        let ink = match (e.gray, chosen) {
            (true, _) => SHADE,
            (_, true) => LIGHT,
            _ => INK,
        };
        if e.ticked {
            c.fill(R::new(row.x + 7, row.y + 7, 6, 6), ink);
        }
        c.access(row.x + 22, row.y + 1, &e.label, ink);
        let w = c.width(e.keys, false);
        c.text(row.right() - w - 10, row.y + 1, e.keys, ink);
    }
}

#[cfg(test)]
mod tests {
    use super::{bands, refers_to};
    use crate::canvas::{Canvas, R};
    use gridcraft_core::RangeRef;

    #[test]
    fn one_changed_pixel_changes_its_strip_only() {
        let mut c = Canvas::new(50, 40);
        let r = R::new(3, 2, 40, 30);
        let before = bands(&c, r);
        c.fill(R::new(20, 15, 1, 1), 0x0000_0001);
        let after = bands(&c, r);
        let changed: Vec<usize> = (0..before.len()).filter(|i| before[*i] != after[*i]).collect();
        assert_eq!(changed, [1]);
    }

    #[test]
    fn a_name_is_found_by_its_range() {
        let r = RangeRef::parse("B2:C9").expect("a range");
        assert!(refers_to("='Data 2'!$B$2:$C$9", "Data 2", r));
        assert!(!refers_to("=Sheet1!$B$2:$C$9", "Data 2", r));
        assert!(!refers_to("=SUM(Sheet1!$B$2:$C$9)", "Sheet1", r));
    }
}
