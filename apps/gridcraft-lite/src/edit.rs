//! Typing in a cell: the text, its caret, and references picked with the arrow keys or the mouse.
use gridcraft_core::{CellRef, RangeRef, col_to_letters, letters_to_col};
use gridcraft_engine::regional;
use gridcraft_formula::{self as formula, FormulaLocale};
use gridcraft_model::Workbook;

use crate::form::{BACKSPACE, DELETE, END, HOME, LEFT, RIGHT};

/// Longest text a cell takes.
const LIMIT: usize = 32_767;

/// The reference the arrow keys or mouse are moving, in place of the text at `from`.
#[derive(Clone, Copy)]
pub(crate) struct Point {
    from: usize,
    len: usize,
    pub anchor: CellRef,
    pub end: CellRef,
}

pub(crate) struct Edit {
    pub cell: CellRef,
    /// The sheet of the cell. Pointing may show another one.
    pub sheet: usize,
    chars: Vec<char>,
    pub caret: usize,
    /// The other end of the marked text.
    pub mark: usize,
    /// Typing over a cell: arrow keys enter the text and move on.
    pub typed: bool,
    /// The caret is in the formula bar.
    pub in_bar: bool,
    pub point: Option<Point>,
}

impl Edit {
    pub fn new(cell: CellRef, sheet: usize, text: &str, typed: bool) -> Self {
        let chars: Vec<char> = text.chars().collect();
        let caret = chars.len();
        Self { cell, sheet, chars, caret, mark: caret, typed, in_bar: false, point: None }
    }

    pub fn text(&self) -> String {
        self.chars.iter().collect()
    }

    pub fn before(&self, at: usize) -> String {
        self.chars[..at.min(self.chars.len())].iter().collect()
    }

    pub fn len(&self) -> usize {
        self.chars.len()
    }

    /// The marked text as a start and an end.
    pub fn marked(&self) -> (usize, usize) {
        (self.caret.min(self.mark), self.caret.max(self.mark))
    }

    pub fn is_formula(&self) -> bool {
        matches!(self.chars.first(), Some('=' | '+' | '-'))
    }

    pub fn insert(&mut self, text: &str) {
        let (from, to) = self.marked();
        let room = LIMIT.saturating_sub(self.chars.len() - (to - from));
        let new: Vec<char> = text.chars().take(room).collect();
        self.caret = from + new.len();
        self.mark = self.caret;
        self.chars.splice(from..to, new);
        self.point = None;
    }

    pub fn set_caret(&mut self, at: usize, extend: bool) {
        self.caret = at.min(self.chars.len());
        if !extend {
            self.mark = self.caret;
        }
        self.point = None;
    }

    pub fn select_all(&mut self) {
        self.set_caret(self.chars.len(), false);
        self.mark = 0;
    }

    /// A caret or deleting key. False when the key is not one.
    pub fn key(&mut self, key: u32, shift: bool, ctrl: bool) -> bool {
        let len = self.chars.len();
        let word = |mut at: usize, step: isize| {
            let part = |i: usize| self.chars.get(i).is_some_and(|c| c.is_alphanumeric());
            let look = |at: usize| if step < 0 { at.wrapping_sub(1) } else { at };
            while look(at) < len && !part(look(at)) {
                at = at.saturating_add_signed(step);
            }
            while look(at) < len && part(look(at)) {
                at = at.saturating_add_signed(step);
            }
            at
        };
        match key {
            LEFT => self.set_caret(if ctrl { word(self.caret, -1) } else { self.caret.saturating_sub(1) }, shift),
            RIGHT => self.set_caret(if ctrl { word(self.caret, 1) } else { self.caret + 1 }, shift),
            HOME => self.set_caret(0, shift),
            END => self.set_caret(len, shift),
            BACKSPACE | DELETE => {
                if self.caret == self.mark {
                    self.mark = if key == BACKSPACE { self.caret.saturating_sub(1) } else { (self.caret + 1).min(len) };
                }
                self.insert("");
            }
            _ => return false,
        }
        true
    }

    /// Whether a reference can stand at the caret: in a formula, after an operator, or in place of
    /// the reference being picked.
    pub fn wants_reference(&self) -> bool {
        let last = self.chars[..self.caret].iter().rev().find(|c| **c != ' ');
        self.is_formula() && (self.point.is_some() || last.is_some_and(|c| "=(+-*/^&<>,;:{".contains(*c)))
    }

    /// Put or change the reference being picked. `sheet` is the name of another sheet it is on.
    pub fn refer(&mut self, anchor: CellRef, end: CellRef, sheet: Option<&str>) {
        let range = RangeRef::new(anchor, end);
        let name = sheet.map(|s| format!("{}!", formula::quote_sheet(s))).unwrap_or_default();
        let text = format!("{name}{}", range.a1());
        if let Some(p) = self.point {
            (self.mark, self.caret) = (p.from, p.from + p.len);
        }
        let from = self.marked().0;
        self.insert(&text);
        self.point = Some(Point { from, len: self.caret - from, anchor, end });
    }

    /// F4: `A1`, `$A$1`, `A$1`, `$A1` in turn, for the reference at the caret.
    pub fn cycle(&mut self) {
        let part = |c: &char| c.is_ascii_alphanumeric() || *c == '$';
        let from = self.chars[..self.caret].iter().rposition(|c| !part(c)).map_or(0, |i| i + 1);
        let to = self.chars[self.caret..].iter().position(|c| !part(c)).map_or(self.chars.len(), |i| self.caret + i);
        let word: String = self.chars[from..to].iter().collect();
        let plain = word.replace('$', "");
        let Some(cell) = CellRef::parse(&plain) else { return };
        let (col, row) = (word.starts_with('$'), word.get(1..).is_some_and(|w| w.contains('$')));
        let (col, row) = match (col, row) {
            (false, false) => (true, true),
            (true, true) => (false, true),
            (false, true) => (true, false),
            (true, false) => (false, false),
        };
        let sign = |on: bool| if on { "$" } else { "" };
        (self.mark, self.caret) = (from, to);
        self.insert(&format!("{}{}{}{}", sign(col), col_to_letters(cell.col), sign(row), cell.row + 1));
    }

    /// Ranges of the cell's own sheet that the formula names, to outline them.
    pub fn ranges(&self) -> Vec<RangeRef> {
        if !self.is_formula() {
            return Vec::new();
        }
        let text = self.text().replace('$', "");
        let (mut quoted, mut found) = (false, Vec::new());
        for word in text.split(|c: char| {
            quoted ^= c == '"';
            quoted || !(c.is_ascii_alphanumeric() || matches!(c, ':' | '!' | '\''))
        }) {
            let (a, b) = word.split_once(':').unwrap_or((word, word));
            let line = |w: &str| w.chars().all(|c| c.is_ascii_alphabetic()) && letters_to_col(w).is_some();
            let whole = word.contains(':') && line(a) && line(b);
            if (whole || CellRef::parse(a).is_some() && CellRef::parse(b).is_some())
                && let Some(r) = RangeRef::parse(word)
            {
                found.push(r);
            }
        }
        found
    }

    /// The start of a function name ending at the caret, and where it begins.
    pub fn name_at_caret(&self) -> Option<(usize, String)> {
        let word = |c: &char| c.is_ascii_alphanumeric() || matches!(c, '.' | '_');
        let before = self.chars.get(..self.caret)?;
        if !self.is_formula() || self.point.is_some() || self.chars.get(self.caret).is_some_and(word) {
            return None;
        }
        // Inside quotes it is text.
        if before.iter().filter(|c| **c == '"').count() % 2 == 1 {
            return None;
        }
        let from = before.iter().rposition(|c| !word(c)).map_or(0, |i| i + 1);
        let operator = before.get(..from)?.iter().rev().find(|c| **c != ' ').is_some_and(|c| "=(+-*/^&<>,;:{".contains(*c));
        let name: String = before.get(from..)?.iter().collect();
        (operator && name.starts_with(|c: char| c.is_ascii_alphabetic())).then_some((from, name))
    }

    /// The function whose arguments the caret is among.
    pub fn function(&self) -> Option<String> {
        if !self.is_formula() {
            return None;
        }
        let mut depth = 0;
        for i in (0..self.caret).rev() {
            match self.chars[i] {
                ')' => depth += 1,
                '(' if depth > 0 => depth -= 1,
                '(' => {
                    let from = self.chars[..i].iter().rposition(|c| !(c.is_ascii_alphanumeric() || matches!(c, '.' | '_'))).map_or(0, |k| k + 1);
                    let name: String = self.chars[from..i].iter().collect();
                    return Some(name.to_ascii_uppercase()).filter(|n| !n.is_empty());
                }
                _ => {}
            }
        }
        None
    }
}

/// The formula syntax of a region: a decimal comma needs `;` between arguments.
pub(crate) fn syntax(wb: &Workbook) -> FormulaLocale {
    if wb.region.decimal == ',' { FormulaLocale::DecimalComma } else { FormulaLocale::En }
}

/// What a cell gets as the engine reads it, from text typed with the region's separators.
pub(crate) fn canonical(text: &str, wb: &Workbook, sheet: usize) -> Result<String, String> {
    let locale = syntax(wb);
    if locale == FormulaLocale::En {
        return Ok(text.to_owned());
    }
    // `-1,5` is a number.
    let (constant, _) = regional::typed(text, wb);
    let signed = constant == text && !text.starts_with('=') && gridcraft_core::parse::starts_formula(text) && text.trim().parse::<f64>().is_err();
    if !(text.starts_with('=') || signed) {
        return Ok(constant);
    }
    let known = |name: &str| wb.name(name, sheet).is_some() || wb.table(name).is_some();
    let body = if signed { format!("={text}") } else { text.to_owned() };
    match formula::parse_closing_parens(&body, |t| formula::parse_input(t, locale, known)) {
        Ok(expr) => Ok(format!("={}", formula::print(&expr))),
        // A sign before something that is no formula is text.
        Err(_) if signed => Ok(format!("'{text}")),
        Err(e) => Err(e.to_string()),
    }
}

/// A cell's stored formula with the region's separators.
pub(crate) fn local(text: &str, wb: &Workbook, sheet: usize) -> String {
    let locale = syntax(wb);
    let Some(body) = text.strip_prefix('=').filter(|_| locale != FormulaLocale::En) else { return text.to_owned() };
    let known = |name: &str| wb.name(name, sheet).is_some() || wb.table(name).is_some();
    let shown = formula::parse(body).and_then(|expr| formula::print_input(&expr, locale, known));
    shown.map_or_else(|_| text.to_owned(), |t| format!("={t}"))
}

#[cfg(test)]
mod tests {
    use super::{Edit, canonical, local};
    use crate::form::{BACKSPACE, LEFT};
    use gridcraft_core::{CellRef, region};
    use gridcraft_model::Workbook;

    fn at(a1: &str) -> CellRef {
        CellRef::parse(a1).expect("a cell")
    }

    #[test]
    fn picked_references_replace_each_other_until_something_is_typed() {
        let mut e = Edit::new(at("C1"), 0, "=SUM(", true);
        assert!(e.wants_reference());
        e.refer(at("A1"), at("A1"), None);
        e.refer(at("A1"), at("A9"), None);
        assert_eq!(e.text(), "=SUM(A1:A9");
        e.insert(";");
        e.refer(at("B2"), at("B2"), Some("Data 2"));
        assert_eq!(e.text(), "=SUM(A1:A9;'Data 2'!B2");
        e.insert(")");
        assert!(!e.wants_reference());
        assert_eq!(e.ranges().len(), 1, "the reference to another sheet has no outline here");
        assert_eq!(e.function(), None);
        e.key(LEFT, false, false);
        assert_eq!(e.function().as_deref(), Some("SUM"));
    }

    #[test]
    fn a_function_name_is_recognised_where_one_can_stand() {
        let name = |text: &str| Edit::new(at("A1"), 0, text, true).name_at_caret().map(|n| n.1);
        assert_eq!(name("=su").as_deref(), Some("su"));
        assert_eq!(name("=A1+IF(B1>0;ro").as_deref(), Some("ro"));
        for not_one in ["su", "=\"su", "=12", "=SUM(", "=A1 b"] {
            assert_eq!(name(not_one), None, "{not_one}");
        }
    }

    #[test]
    fn f4_goes_through_the_kinds_of_reference() {
        let mut e = Edit::new(at("A1"), 0, "=A1*b7", false);
        for want in ["=A1*$B$7", "=A1*B$7", "=A1*$B7", "=A1*B7"] {
            e.cycle();
            assert_eq!(e.text(), want);
        }
    }

    #[test]
    fn marked_text_is_replaced_and_letters_stay_whole() {
        let mut e = Edit::new(at("A1"), 0, "naïve", false);
        e.key(BACKSPACE, false, false);
        e.key(LEFT, true, false);
        e.key(LEFT, true, false);
        e.insert("é");
        assert_eq!(e.text(), "naé");
    }

    #[test]
    fn indonesian_formulas_use_commas_for_decimals() {
        let mut wb = Workbook::new();
        assert_eq!(canonical("=ROUND(1.5,1)", &wb, 0).as_deref(), Ok("=ROUND(1.5,1)"));
        wb.region = region::lookup("id");
        assert_eq!(canonical("=round(A1*1,5;2", &wb, 0).as_deref(), Ok("=ROUND(A1*1.5,2)"));
        assert_eq!(local("=ROUND(A1*1.5,2)", &wb, 0), "=ROUND(A1*1,5;2)");
        for (text, want) in [("-1.250,5", "-1,250.5"), ("-7", "-7"), ("Total; akhir", "Total; akhir"), ("'=1;2", "'=1;2"), ("-1,5*A1", "=-1.5*A1")] {
            assert_eq!(canonical(text, &wb, 0).as_deref(), Ok(want));
        }
        assert!(canonical("=SUM(1;;(", &wb, 0).is_err());
    }
}
