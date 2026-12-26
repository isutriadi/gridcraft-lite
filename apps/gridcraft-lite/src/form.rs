//! One dialog box: labelled fields in rows, on tabs if there are many, a drop-down list and buttons.
//! Everything works from the keyboard.
use crate::lang::{fill, tr};

use crate::canvas::{Canvas, FACE, INK, LIGHT, R, SELECT, SHADE};
use crate::colors::{self, Picked, Picker};
use crate::fonts::{UI, fonts};

pub(crate) const LINE_H: i32 = 18;
const ROW: i32 = 26;
const TITLE: i32 = 22;
const TAB_H: i32 = 24;
const LABEL: i32 = 112;
const PAD: i32 = 12;
/// Of a dialog, in a window wide enough.
const WIDTH: i32 = 430;
const BUTTON: (i32, i32) = (92, 24);
const PALETTE: (i32, i32) = (16, 24);

pub(crate) const BACKSPACE: u32 = 0xff08;
pub(crate) const TAB: u32 = 0xff09;
pub(crate) const BACKTAB: u32 = 0xfe20;
pub(crate) const ENTER: u32 = 0xff0d;
pub(crate) const PAD_ENTER: u32 = 0xff8d;
pub(crate) const ESCAPE: u32 = 0xff1b;
pub(crate) const HOME: u32 = 0xff50;
pub(crate) const LEFT: u32 = 0xff51;
pub(crate) const UP: u32 = 0xff52;
pub(crate) const RIGHT: u32 = 0xff53;
pub(crate) const DOWN: u32 = 0xff54;
pub(crate) const PAGE_UP: u32 = 0xff55;
pub(crate) const PAGE_DOWN: u32 = 0xff56;
pub(crate) const END: u32 = 0xff57;
pub(crate) const DELETE: u32 = 0xffff;

/// A scrolling list: under a toolbar box, under a dialog's choice, or inside a dialog.
#[derive(Default)]
pub(crate) struct List {
    pub items: Vec<String>,
    pub sel: Option<usize>,
    pub top: usize,
    pub r: R,
    /// The items are words of the program, shown translated, and not names or suggestions.
    pub words: bool,
}

impl List {
    pub fn drop(items: Vec<String>, words: bool, sel: Option<usize>, below: R, window: R) -> Self {
        let want = items.len().min(14) as i32 * LINE_H + 4;
        let (under, over) = (window.bottom() - below.bottom(), below.y - window.y);
        let h = want.min(under.max(over));
        let y = if h <= under { below.bottom() } else { below.y - h };
        let mut list = Self { items, sel, top: 0, r: R::new(below.x, y, below.w, h), words };
        // Wide enough for its items, within the window.
        let widest = list.items.iter().map(|i| list.shown(i)).map(|t| fonts().width(UI, t)).max().unwrap_or(0);
        let bar = if want > h || list.items.len() > 14 { 16 } else { 0 };
        list.r.w = (widest + 14 + bar).clamp(below.w, below.w.max(360)).min(window.w);
        list.r.x = below.x.min(window.right() - list.r.w).max(window.x);
        list.reveal();
        list
    }

    fn shown<'a>(&self, text: &'a str) -> &'a str {
        if self.words { tr(text) } else { text }
    }

    pub fn lines(&self) -> usize {
        ((self.r.h - 4) / LINE_H).max(1) as usize
    }

    pub fn scroll(&mut self, by: isize) {
        self.top = self.top.saturating_add_signed(by).min(self.items.len().saturating_sub(self.lines()));
    }

    pub fn reveal(&mut self) {
        if let Some(sel) = self.sel {
            self.top = self.top.min(sel).max((sel + 1).saturating_sub(self.lines()));
        }
        self.scroll(0);
    }

    pub fn step(&mut self, key: u32) -> bool {
        let Some(last) = self.items.len().checked_sub(1) else { return false };
        let (at, page) = (self.sel, self.lines());
        self.sel = Some(match key {
            UP => at.map_or(0, |s| s.saturating_sub(1)),
            DOWN => at.map_or(0, |s| (s + 1).min(last)),
            PAGE_UP => at.map_or(0, |s| s.saturating_sub(page)),
            PAGE_DOWN => at.map_or(0, |s| (s + page).min(last)),
            HOME => 0,
            END => last,
            _ => return false,
        });
        self.reveal();
        true
    }

    /// Select the next item that starts with `c`.
    pub fn jump(&mut self, c: char) {
        let n = self.items.len();
        let from = self.sel.map_or(0, |s| s + 1);
        let starts = |i: &usize| self.shown(&self.items[*i]).chars().next().is_some_and(|x| x.to_lowercase().eq(c.to_lowercase()));
        if let Some(i) = (0..n).map(|k| (from + k) % n).find(starts) {
            self.sel = Some(i);
            self.reveal();
        }
    }

    fn track(&self) -> R {
        R::new(self.r.right() - 16, self.r.y + 2, 14, self.r.h - 4)
    }

    /// Item under the pointer. The scroll strip pages instead.
    pub fn at(&mut self, x: i32, y: i32) -> Option<usize> {
        if self.items.len() > self.lines() && self.track().has(x, y) {
            let page = self.lines() as isize;
            self.scroll(if y < self.track().y + self.track().h / 2 { -page } else { page });
            return None;
        }
        let row = usize::try_from((y - self.r.y - 2).div_euclid(LINE_H)).ok()?;
        Some(self.top + row).filter(|i| self.r.has(x, y) && *i < self.items.len())
    }

    pub fn draw(&self, c: &mut Canvas) {
        c.sunken(self.r, LIGHT);
        let many = self.items.len() > self.lines();
        let w = self.r.w - 4 - if many { 14 } else { 0 };
        for (i, text) in self.items.iter().enumerate().skip(self.top).take(self.lines()) {
            let row = R::new(self.r.x + 2, self.r.y + 2 + (i - self.top) as i32 * LINE_H, w, LINE_H);
            let chosen = self.sel == Some(i);
            if chosen {
                c.fill(row, SELECT);
            }
            c.text_in(R::new(row.x + 4, row.y, row.w - 4, row.h), self.shown(text), if chosen { LIGHT } else { INK });
        }
        if many {
            let t = self.track();
            c.fill(t, 0xe8e6e0);
            let h = (t.h * self.lines() as i32 / self.items.len() as i32).max(14);
            let y = (t.h - h) * self.top as i32 / (self.items.len() - self.lines()).max(1) as i32;
            c.raised(R::new(t.x, t.y + y, t.w, h));
        }
    }
}

pub(crate) enum Kind {
    Text,
    Check(bool),
    Choice,
    /// A colour, or the words for none of them.
    Color(&'static str),
    List,
    /// A grid of characters.
    Palette,
    Note,
    /// Pixels this wide.
    Picture(Vec<u32>, i32),
}

pub(crate) struct Field {
    pub id: &'static str,
    label: &'static str,
    kind: Kind,
    pub text: String,
    pub list: List,
    /// Two half-width fields share a row.
    half: bool,
    /// The dialog's tab it is on.
    tab: usize,
    height: i32,
    caret: usize,
    /// Typing replaces text the keyboard has just entered.
    fresh: bool,
    first: String,
}

impl Field {
    fn new(id: &'static str, label: &'static str, kind: Kind) -> Self {
        Self {
            id,
            label,
            kind,
            text: String::new(),
            list: List::default(),
            half: false,
            tab: 0,
            height: ROW,
            caret: 0,
            fresh: true,
            first: String::new(),
        }
    }

    pub fn text(id: &'static str, label: &'static str, value: impl Into<String>) -> Self {
        let mut f = Self::new(id, label, Kind::Text);
        f.set(value.into());
        f
    }

    pub fn number(id: &'static str, label: &'static str, value: f64) -> Self {
        Self::text(id, label, number(value))
    }

    pub fn check(id: &'static str, label: &'static str, on: bool) -> Self {
        Self::new(id, label, Kind::Check(on)).half()
    }

    pub fn choice(id: &'static str, label: &'static str, items: Vec<String>, value: &str) -> Self {
        let mut f = Self::new(id, label, Kind::Choice);
        f.list.sel = items.iter().position(|i| i == value);
        f.list.items = items;
        f.list.words = !matches!(id, "font" | "sheet" | "column" | "column2" | "column3" | "format" | "field" | "series");
        value.clone_into(&mut f.text);
        f
    }

    /// `value` is a colour as [`Picked::Color`] has it, and `none` the words for no colour.
    pub fn color(id: &'static str, label: &'static str, none: &'static str, value: &str) -> Self {
        let mut f = Self::new(id, label, Kind::Color(none));
        value.clone_into(&mut f.text);
        f
    }

    pub fn list(id: &'static str, items: Vec<String>, sel: Option<usize>, lines: i32) -> Self {
        let mut f = Self::new(id, "", Kind::List);
        f.list = List { items, sel, ..List::default() };
        f.height = lines * LINE_H + 10;
        f
    }

    pub fn palette(id: &'static str, chars: &str) -> Self {
        let mut f = Self::new(id, "", Kind::Palette);
        f.list.items = chars.chars().map(String::from).collect();
        f.list.sel = Some(0);
        f.height = (f.list.items.len() as i32 + PALETTE.0 - 1) / PALETTE.0 * PALETTE.1 + 6;
        f
    }

    /// A drawing as it is, `width` pixels a row.
    pub fn picture(pixels: Vec<u32>, width: i32) -> Self {
        let height = pixels.len() as i32 / width.max(1);
        let mut f = Self::new("", "", Kind::Picture(pixels, width));
        f.height = height + 8;
        f
    }

    pub fn note(text: impl Into<String>) -> Self {
        let mut f = Self::new("", "", Kind::Note);
        f.text = text.into();
        f.height = 20;
        f
    }

    /// A value the dialog carries without showing it.
    pub fn hidden(id: &'static str, value: &str) -> Self {
        let mut f = Self::note(value);
        (f.id, f.tab) = (id, usize::MAX);
        f
    }

    pub fn half(mut self) -> Self {
        self.half = true;
        self
    }

    pub fn tab(mut self, tab: usize) -> Self {
        self.tab = tab;
        self
    }

    pub fn set(&mut self, text: String) {
        self.caret = text.chars().count();
        self.fresh = true;
        self.text = text;
    }

    fn value(&self) -> String {
        match self.kind {
            Kind::Check(on) => on.to_string(),
            Kind::List | Kind::Palette => self.list.sel.and_then(|i| self.list.items.get(i)).cloned().unwrap_or_default(),
            _ => self.text.trim().to_owned(),
        }
    }

    fn edit(&mut self, key: u32, typed: Option<char>) -> bool {
        let at = |text: &str, i: usize| text.char_indices().nth(i).map_or(text.len(), |(b, _)| b);
        let len = self.text.chars().count();
        if self.fresh && (typed.is_some() || matches!(key, BACKSPACE | DELETE)) {
            self.text.clear();
            self.caret = 0;
        }
        let was = std::mem::take(&mut self.fresh);
        match key {
            LEFT => self.caret = self.caret.saturating_sub(1),
            RIGHT => self.caret = (self.caret + 1).min(len),
            HOME => self.caret = 0,
            END => self.caret = len,
            BACKSPACE if self.caret > 0 => {
                self.caret -= 1;
                self.text.remove(at(&self.text, self.caret));
            }
            DELETE if self.caret < self.text.chars().count() => {
                self.text.remove(at(&self.text, self.caret));
            }
            BACKSPACE | DELETE => {}
            _ => {
                let Some(c) = typed.filter(|_| len < 1024) else {
                    self.fresh = was;
                    return false;
                };
                self.text.insert(at(&self.text, self.caret), c);
                self.caret += 1;
            }
        }
        true
    }
}

/// At most two decimals, without trailing zeros.
pub(crate) fn number(v: f64) -> String {
    let s = format!("{v:.2}");
    s.trim_end_matches('0').trim_end_matches('.').to_owned()
}

#[derive(Debug, PartialEq)]
pub(crate) enum Reply {
    Stay,
    Press(usize),
    Cancel,
    /// A list or choice took a new value.
    Pick(&'static str),
    /// A list item was opened with Enter or a double click.
    Open(&'static str),
}

pub(crate) struct Form {
    pub name: &'static str,
    title: String,
    pub fields: Vec<Field>,
    tabs: &'static [&'static str],
    tab: usize,
    buttons: Vec<&'static str>,
    /// Field, then button positions.
    focus: usize,
    pub message: String,
    pub r: R,
    open: Option<List>,
    colors: Option<Picker>,
    down: Option<usize>,
}

impl Form {
    pub fn new(name: &'static str, title: impl Into<String>, fields: Vec<Field>, buttons: &[&'static str]) -> Self {
        let mut form = Self {
            name,
            title: title.into(),
            fields,
            tabs: &[],
            tab: 0,
            buttons: buttons.to_vec(),
            focus: 0,
            message: String::new(),
            r: R::default(),
            open: None,
            colors: None,
            down: None,
        };
        for f in &mut form.fields {
            f.first = f.value();
        }
        form.focus = form.first_stop();
        form
    }

    pub fn tabbed(mut self, tabs: &'static [&'static str]) -> Self {
        self.tabs = tabs;
        self
    }

    fn first_stop(&self) -> usize {
        (0..self.stops()).find(|i| self.stoppable(*i)).unwrap_or(0)
    }

    /// Show another tab.
    fn open_tab(&mut self, tab: usize) {
        self.tab = tab;
        self.focus = self.first_stop();
    }

    /// A list or palette is open over the dialog and answers first.
    fn dropped(&self) -> bool {
        self.open.is_some() || self.colors.is_some()
    }

    /// Ctrl+Tab and Ctrl+Page Down go through the tabs.
    pub fn next_tab(&mut self, back: bool) {
        if let n @ 1.. = self.tabs.len()
            && !self.dropped()
        {
            self.open_tab((self.tab + if back { n - 1 } else { 1 }) % n);
        }
    }

    fn shows(&self, i: usize) -> bool {
        self.fields.get(i).is_none_or(|f| f.tab == self.tab)
    }

    fn tab_rect(&self, c: &Canvas, i: usize) -> R {
        let w = |t: &str| c.width(tr(t), false) + 16;
        let x: i32 = self.tabs[..i].iter().map(|t| w(t)).sum();
        R::new(self.r.x + 8 + x, self.r.y + TITLE + 2, w(self.tabs[i]), TAB_H - 4)
    }

    pub fn get(&self, id: &str) -> String {
        self.fields.iter().find(|f| f.id == id).map(Field::value).unwrap_or_default()
    }

    pub fn on(&self, id: &str) -> bool {
        self.get(id) == "true"
    }

    /// The field holds something other than what the dialog opened with.
    pub fn changed(&self, id: &str) -> bool {
        self.fields.iter().any(|f| f.id == id && f.value() != f.first)
    }

    /// A length or count. Commas work as decimal points.
    pub fn num(&self, id: &str) -> Result<f64, String> {
        let text = self.get(id).replace(',', ".");
        let label = self.fields.iter().find(|f| f.id == id).map_or(id, |f| f.label);
        text.parse().ok().filter(|v: &f64| v.is_finite()).ok_or_else(|| fill(tr("{0}: enter a number"), &[tr(label)]))
    }

    /// Each word of the program in this dialog and the width it has. Notes are translated before.
    #[cfg(test)]
    pub fn words(&self) -> Vec<(&str, i32)> {
        let mut all = vec![(self.title.as_str(), 400)];
        all.extend(self.tabs.iter().map(|t| (*t, 90)));
        all.extend(self.buttons.iter().map(|b| (*b, self.button_width() - 8)));
        for f in &self.fields {
            let room = match (&f.kind, f.half) {
                (Kind::Check(_), _) => 430 / 2 - PAD - 4 - 19,
                (_, true) => 96 - 4,
                _ => LABEL - 4,
            };
            all.push((f.label, room));
            if let Kind::Color(none) = f.kind {
                all.push((none, 140));
            }
            // Papers and dates are names that stay as they are.
            if f.list.words && !matches!(f.id, "paper" | "date") {
                all.extend(f.list.items.iter().map(|i| (i.as_str(), if f.half { 80 } else { 260 })));
            }
        }
        all.retain(|(text, _)| !text.is_empty());
        all
    }

    /// The field the keys go to.
    pub fn focused(&mut self) -> Option<&mut Field> {
        self.fields.get_mut(self.focus)
    }

    /// A press on the title bar, which drags the dialog.
    pub fn on_title(&self, x: i32, y: i32) -> bool {
        !self.dropped() && R::new(self.r.x, self.r.y, self.r.w, TITLE).has(x, y)
    }

    /// Put the dialog's corner at `(x, y)`, keeping the title bar in the window.
    pub fn move_to(&mut self, x: i32, y: i32, window: R) {
        let x = x.clamp(window.x + 40 - self.r.w, window.right() - 40);
        let y = y.clamp(window.y, window.bottom() - TITLE);
        let (dx, dy) = (x - self.r.x, y - self.r.y);
        self.r = R::new(x, y, self.r.w, self.r.h);
        for f in &mut self.fields {
            f.list.r = R::new(f.list.r.x + dx, f.list.r.y + dy, f.list.r.w, f.list.r.h);
        }
    }

    pub fn field(&mut self, id: &str) -> Option<&mut Field> {
        self.fields.iter_mut().find(|f| f.id == id)
    }

    fn stops(&self) -> usize {
        self.fields.len() + self.buttons.len()
    }

    fn stoppable(&self, i: usize) -> bool {
        self.fields.get(i).is_none_or(|f| f.tab == self.tab && !matches!(f.kind, Kind::Note | Kind::Picture(..)))
    }

    /// Everything the dialog paints over, its open list included.
    pub fn extent(&self) -> R {
        let over = self.open.as_ref().map(|l| l.r).or(self.colors.as_ref().map(|p| p.r));
        over.map_or(self.r, |r| self.r.join(r))
    }

    pub fn place(&mut self, window: R) {
        let w = WIDTH.min(window.w);
        let top = TITLE + 8 + if self.tabs.is_empty() { 0 } else { TAB_H };
        let (mut y, mut tab, mut low) = (top, 0, top);
        let mut left = false;
        let mut rows = Vec::new();
        for f in &self.fields {
            if f.tab == usize::MAX {
                rows.push((0, 0, 0));
                continue;
            }
            if f.tab != tab {
                (tab, y, left) = (f.tab, top, false);
            }
            if f.half && left {
                rows.push((w / 2, y - f.height, w / 2 - PAD));
                left = false;
            } else {
                rows.push((PAD, y, if f.half { w / 2 - PAD - 4 } else { w - 2 * PAD }));
                y += f.height;
                left = f.half;
            }
            low = low.max(y);
        }
        let h = low + 20 + BUTTON.1 + 12;
        self.r = R::new((window.w - w) / 2, ((window.h - h) / 2).max(0), w, h);
        for (f, (x, y, w)) in self.fields.iter_mut().zip(rows) {
            f.list.r = match f.kind {
                Kind::List | Kind::Palette => R::new(self.r.x + x, self.r.y + y, w, f.height - 6),
                Kind::Note | Kind::Check(_) => R::new(self.r.x + x, self.r.y + y, w, f.height - 4),
                Kind::Picture(_, wide) => R::new(self.r.x + (self.r.w - wide) / 2, self.r.y + y, wide, f.height - 8),
                _ => {
                    let label = if f.half { 96 } else { LABEL };
                    R::new(self.r.x + x + label, self.r.y + y, w - label, f.height - 4)
                }
            };
            if matches!(f.kind, Kind::List) {
                f.list.reveal();
            }
        }
    }

    /// Move the dialog up or down.
    pub fn shift_to(&mut self, y: i32) {
        let by = y - self.r.y;
        self.r.y = y;
        for f in &mut self.fields {
            f.list.r.y += by;
        }
    }

    /// Narrower when a row of them would not fit.
    fn button_width(&self) -> i32 {
        BUTTON.0.min((WIDTH - 2 * PAD + 6) / (self.buttons.len() as i32).max(1) - 6)
    }

    fn button(&self, i: usize) -> R {
        let from_right = (self.buttons.len() - i) as i32;
        let w = self.button_width();
        R::new(self.r.right() - PAD + 6 - from_right * (w + 6), self.r.bottom() - BUTTON.1 - 10, w, BUTTON.1)
    }

    fn drop_list(&mut self, window: R) {
        let Some(f) = self.fields.get(self.focus) else { return };
        match f.kind {
            Kind::Choice => self.open = Some(List::drop(f.list.items.clone(), f.list.words, f.list.sel, f.list.r, window)),
            Kind::Color(none) => self.colors = Some(Picker::new(none, &f.text, f.list.r, window)),
            _ => {}
        }
    }

    fn picked(&mut self, picked: Picked) -> Reply {
        if picked == Picked::Nothing {
            return Reply::Stay;
        }
        self.colors = None;
        let (Picked::Color(color), Some(f)) = (picked, self.fields.get_mut(self.focus)) else { return Reply::Stay };
        f.text = color;
        Reply::Pick(f.id)
    }

    fn choose(&mut self, i: Option<usize>) -> Reply {
        self.open = None;
        let Some(f) = self.fields.get_mut(self.focus) else { return Reply::Stay };
        f.list.sel = i;
        if let Some(text) = i.and_then(|i| f.list.items.get(i)) {
            f.text.clone_from(text);
        }
        Reply::Pick(f.id)
    }

    fn advance(&mut self, back: bool) {
        let n = self.stops();
        for _ in 0..n {
            self.focus = (self.focus + if back { n - 1 } else { 1 }) % n;
            if self.stoppable(self.focus) {
                break;
            }
        }
        if let Some(f) = self.fields.get_mut(self.focus) {
            f.fresh = true;
        }
    }

    pub fn key(&mut self, key: u32, typed: Option<char>, window: R) -> Reply {
        if let Some(colors) = &mut self.colors {
            let picked = colors.key(key);
            return self.picked(picked);
        }
        if let Some(open) = &mut self.open {
            match key {
                ESCAPE => self.open = None,
                ENTER | PAD_ENTER | TAB => {
                    let sel = open.sel;
                    return self.choose(sel);
                }
                _ if open.step(key) => {}
                _ => typed.into_iter().for_each(|c| open.jump(c)),
            }
            return Reply::Stay;
        }
        self.message.clear();
        match key {
            ESCAPE => return Reply::Cancel,
            TAB => self.advance(false),
            BACKTAB => self.advance(true),
            _ => {}
        }
        if matches!(key, TAB | BACKTAB) {
            return Reply::Stay;
        }
        if let Some(b) = self.focus.checked_sub(self.fields.len()) {
            match key {
                ENTER | PAD_ENTER | 0x20 => return Reply::Press(b),
                LEFT | UP => self.advance(true),
                RIGHT | DOWN => self.advance(false),
                _ => {}
            }
            return Reply::Stay;
        }
        let f = &mut self.fields[self.focus];
        let enter = matches!(key, ENTER | PAD_ENTER);
        match &mut f.kind {
            Kind::Check(on) if key == 0x20 => *on = !*on,
            Kind::Choice | Kind::Color(_) if key == 0x20 || key == DOWN => self.drop_list(window),
            Kind::Choice => {
                if let Some(c) = typed {
                    f.list.jump(c);
                    let sel = f.list.sel;
                    return self.choose(sel);
                }
            }
            Kind::List if enter => return Reply::Open(f.id),
            Kind::List => {
                if f.list.step(key) {
                    return Reply::Pick(f.id);
                }
                if let Some(c) = typed {
                    f.list.jump(c);
                    return Reply::Pick(f.id);
                }
            }
            Kind::Palette => {
                let (n, at) = (f.list.items.len(), f.list.sel.unwrap_or(0));
                let row = PALETTE.0 as usize;
                f.list.sel = Some(match key {
                    LEFT => at.saturating_sub(1),
                    RIGHT => (at + 1).min(n - 1),
                    UP => at.checked_sub(row).unwrap_or(at),
                    DOWN => Some(at + row).filter(|i| *i < n).unwrap_or(at),
                    _ => at,
                });
            }
            Kind::Text => {
                f.edit(key, typed);
            }
            _ => {}
        }
        if enter { Reply::Press(0) } else { Reply::Stay }
    }

    pub fn wheel(&mut self, x: i32, y: i32, by: isize) {
        if let Some(open) = &mut self.open {
            open.scroll(by);
        } else if let Some(f) = self.fields.iter_mut().find(|f| f.tab == self.tab && matches!(f.kind, Kind::List) && f.list.r.has(x, y)) {
            f.list.scroll(by);
        }
    }

    pub fn press_tab(&mut self, c: &Canvas, x: i32, y: i32) -> bool {
        let hit = if self.dropped() { None } else { (0..self.tabs.len()).find(|i| self.tab_rect(c, *i).has(x, y)) };
        if let Some(i) = hit {
            self.open_tab(i);
        }
        hit.is_some()
    }

    pub fn press(&mut self, x: i32, y: i32, double: bool, window: R) -> Reply {
        if let Some(colors) = &mut self.colors {
            let picked = colors.press(x, y);
            return self.picked(picked);
        }
        if let Some(open) = &mut self.open {
            if !open.r.has(x, y) {
                self.open = None;
            } else if let Some(i) = open.at(x, y) {
                return self.choose(Some(i));
            }
            return Reply::Stay;
        }
        if let Some(i) = (0..self.buttons.len()).find(|i| self.button(*i).has(x, y)) {
            self.focus = self.fields.len() + i;
            self.down = Some(i);
            return Reply::Stay;
        }
        let Some(i) = (0..self.fields.len()).find(|i| self.stoppable(*i) && self.fields[*i].list.r.has(x, y)) else { return Reply::Stay };
        self.focus = i;
        self.message.clear();
        let f = &mut self.fields[i];
        match &mut f.kind {
            Kind::Check(on) => *on = !*on,
            Kind::Choice | Kind::Color(_) => self.drop_list(window),
            Kind::Text => {
                f.fresh = false;
                f.caret = f.text.chars().count();
            }
            Kind::List => {
                if let Some(hit) = f.list.at(x, y) {
                    f.list.sel = Some(hit);
                    return if double { Reply::Open(f.id) } else { Reply::Pick(f.id) };
                }
            }
            Kind::Palette => {
                let hit = ((y - f.list.r.y) / PALETTE.1 * PALETTE.0 + (x - f.list.r.x) / PALETTE.1) as usize;
                if (x - f.list.r.x) / PALETTE.1 < PALETTE.0 && hit < f.list.items.len() {
                    f.list.sel = Some(hit);
                    if double {
                        return Reply::Press(0);
                    }
                }
            }
            Kind::Note | Kind::Picture(..) => {}
        }
        Reply::Stay
    }

    /// True if there is something new to draw.
    pub fn motion(&mut self, x: i32, y: i32, dragged: bool) -> bool {
        self.colors.as_mut().is_some_and(|p| p.motion(x, y, dragged))
    }

    pub fn release(&mut self, x: i32, y: i32) -> Reply {
        if let Some(colors) = &mut self.colors {
            let picked = colors.release(x, y);
            return self.picked(picked);
        }
        match self.down.take() {
            Some(i) if self.button(i).has(x, y) => Reply::Press(i),
            _ => Reply::Stay,
        }
    }

    pub fn draw(&mut self, c: &mut Canvas) {
        c.raised(self.r);
        c.fill(R::new(self.r.x + 3, self.r.y + 3, self.r.w - 6, TITLE - 4), SELECT);
        c.styled(self.r.x + 9, self.r.y + 3, tr(&self.title), LIGHT, true);
        if !self.tabs.is_empty() {
            let y = self.r.y + TITLE + TAB_H - 3;
            c.fill(R::new(self.r.x + 6, y, self.r.w - 12, 1), LIGHT);
            for (i, tab) in self.tabs.iter().enumerate() {
                let r = self.tab_rect(c, i);
                let r = if i == self.tab { R::new(r.x, r.y - 2, r.w, r.h + 3) } else { r };
                c.fill(r, FACE);
                c.edge(r, LIGHT, SHADE);
                c.fill(R::new(r.x + 1, r.bottom() - 1, r.w - 2, 1), if i == self.tab { FACE } else { LIGHT });
                c.styled(r.x + 8, r.y + 1, tr(tab), INK, false);
            }
        }
        for (i, f) in self.fields.iter().enumerate().filter(|(i, _)| self.shows(*i)) {
            f.draw(c, i == self.focus);
        }
        let status = R::new(self.r.x + PAD, self.r.bottom() - BUTTON.1 - 30, self.r.w - 2 * PAD, LINE_H);
        c.text_in(status, &self.message, SELECT);
        for (i, label) in self.buttons.iter().enumerate() {
            c.button(self.button(i), tr(label), self.focus == self.fields.len() + i, self.down == Some(i));
        }
        if let Some(open) = &self.open {
            open.draw(c);
        }
        if let Some(colors) = &mut self.colors {
            colors.draw(c);
        }
    }
}

impl Field {
    pub fn is_text(&self) -> bool {
        matches!(self.kind, Kind::Text)
    }

    fn draw(&self, c: &mut Canvas, focus: bool) {
        let r = self.list.r;
        let mid = r.y + (r.h - LINE_H) / 2;
        let label = if self.half { 96 } else { LABEL };
        if matches!(self.kind, Kind::Text | Kind::Choice | Kind::Color(_)) {
            c.text_in(R::new(r.x - label, r.y, label - 4, r.h), tr(self.label), INK);
        }
        match &self.kind {
            Kind::Note => c.text_in(r, &self.text, INK),
            Kind::Picture(pixels, _) => {
                c.paste(r, pixels);
                c.frame(R::new(r.x - 1, r.y - 1, r.w + 2, r.h + 2), 1, INK);
            }
            Kind::Check(on) => {
                let b = R::new(r.x, r.y + (r.h - 13) / 2, 13, 13);
                c.sunken(b, LIGHT);
                if *on {
                    c.tick(b);
                }
                c.text(r.x + 19, mid, tr(self.label), INK);
                if focus {
                    let w = c.width(tr(self.label), false);
                    c.dotted(R::new(r.x + 17, mid, w + 4, LINE_H));
                }
            }
            Kind::Text | Kind::Choice | Kind::Color(_) => {
                c.sunken(r, LIGHT);
                let choice = !matches!(self.kind, Kind::Text);
                let inner = R::new(r.x + 3, r.y + 2, r.w - 6 - if choice { 17 } else { 0 }, r.h - 4);
                let lit = focus && (choice || self.fresh && !self.text.is_empty());
                // Long text slides left to keep the caret in the box.
                let before: String = self.text.chars().take(self.caret).collect();
                let pen = if choice { 0 } else { c.width(&before, false) };
                let slide = (pen - inner.w + 4).max(0);
                let w = c.width(&self.text, false).min(inner.w - 2) + 2;
                if lit {
                    c.fill(R::new(inner.x, inner.y, if choice { inner.w } else { w }, inner.h), SELECT);
                }
                let old = c.clip(c.clipped(inner));
                let color = colors::rgb(&self.text).filter(|_| matches!(self.kind, Kind::Color(_)));
                if let Some(color) = color {
                    c.fill(R::new(inner.x + 3, inner.y + 3, 16, inner.h - 6), color);
                    c.edge(R::new(inner.x + 3, inner.y + 3, 16, inner.h - 6), SHADE, SHADE);
                }
                let slide = slide - if color.is_some() { 22 } else { 0 };
                let name = matches!(self.kind, Kind::Color(_)).then(|| colors::name(&self.text));
                let shown = name.as_deref().unwrap_or(if choice { self.list.shown(&self.text) } else { &self.text });
                c.text(inner.x + 1 - slide, mid, shown, if lit { LIGHT } else { INK });
                if focus && !choice {
                    c.fill(R::new(inner.x + 1 + pen - slide, inner.y + 1, 1, inner.h - 2), if lit { SHADE } else { INK });
                }
                c.clip(old);
                if choice {
                    let b = R::new(r.right() - 18, r.y + 2, 16, r.h - 4);
                    c.raised(b);
                    c.arrow(b.x + 8, b.y + b.h / 2, 1, INK);
                }
            }
            Kind::List => {
                self.list.draw(c);
                if focus {
                    c.dotted(r.inset(1));
                }
            }
            Kind::Palette => {
                c.fill(r, FACE);
                for (i, item) in self.list.items.iter().enumerate() {
                    let (col, row) = (i as i32 % PALETTE.0, i as i32 / PALETTE.0);
                    let cell = R::new(r.x + col * PALETTE.1, r.y + row * PALETTE.1, PALETTE.1, PALETTE.1);
                    let chosen = self.list.sel == Some(i);
                    c.sunken(cell, if chosen { SELECT } else { LIGHT });
                    let w = c.width(item, false);
                    c.text(cell.x + (cell.w - w) / 2, cell.y + 3, item, if chosen { LIGHT } else { INK });
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::canvas::Canvas;

    use super::{BACKSPACE, DOWN, ENTER, ESCAPE, Field, Form, LEFT, R, Reply, TAB};

    const WINDOW: R = R { x: 0, y: 0, w: 640, h: 480 };

    fn form() -> Form {
        let choices = vec!["Left".to_owned(), "Right".to_owned()];
        let fields = vec![
            Field::note("Note"),
            Field::text("name", "Name", "old"),
            Field::choice("side", "Side", choices, "Left"),
            Field::check("on", "On", false),
        ];
        let mut form = Form::new("test", "Test", fields, &["OK", "Cancel"]);
        form.place(WINDOW);
        form
    }

    #[test]
    fn keyboard_reaches_every_control() {
        let mut f = form();
        f.key(u32::from('n'), Some('n'), WINDOW);
        f.key(u32::from('é'), Some('é'), WINDOW);
        f.key(LEFT, None, WINDOW);
        f.key(BACKSPACE, None, WINDOW);
        assert_eq!(f.get("name"), "é");
        f.key(TAB, None, WINDOW);
        f.key(DOWN, None, WINDOW);
        f.key(DOWN, None, WINDOW);
        assert_eq!(f.key(ENTER, None, WINDOW), Reply::Pick("side"));
        assert_eq!(f.get("side"), "Right");
        f.key(TAB, None, WINDOW);
        f.key(0x20, Some(' '), WINDOW);
        assert!(f.on("on") && f.changed("on"));
        f.key(TAB, None, WINDOW);
        f.key(TAB, None, WINDOW);
        assert_eq!(f.key(ENTER, None, WINDOW), Reply::Press(1));
        assert_eq!(f.key(ESCAPE, None, WINDOW), Reply::Cancel);
    }

    #[test]
    fn tabs_hide_the_fields_of_the_others() {
        let fields = vec![Field::text("a", "A", "1"), Field::text("b", "B", "2").tab(1)];
        let mut f = Form::new("test", "Test", fields, &["OK"]).tabbed(&["One", "Two"]);
        f.place(WINDOW);
        f.next_tab(false);
        f.key(u32::from('x'), Some('x'), WINDOW);
        assert_eq!((f.get("a").as_str(), f.get("b").as_str()), ("1", "x"));
        let first = f.tab_rect(&Canvas::new(1, 1), 0);
        assert!(f.press_tab(&Canvas::new(1, 1), first.x + 3, first.y + 3));
        f.key(u32::from('y'), Some('y'), WINDOW);
        assert_eq!((f.get("a").as_str(), f.get("b").as_str()), ("y", "x"));
    }

    #[test]
    fn a_button_acts_only_when_released_over_it() {
        let mut f = form();
        let ok = f.button(0);
        f.press(ok.x + 2, ok.y + 2, false, WINDOW);
        assert_eq!(f.release(0, 0), Reply::Stay);
        f.press(ok.x + 2, ok.y + 2, false, WINDOW);
        assert_eq!(f.release(ok.x + 2, ok.y + 2), Reply::Press(0));
    }
}
