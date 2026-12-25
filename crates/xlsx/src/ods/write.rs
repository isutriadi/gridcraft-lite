//! Writing a workbook as an OpenDocument spreadsheet (ODF 1.3 Part 3, §9).

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt::Write as _;

use craft_odf::{PackageWriter, mime};
use craft_xml::{esc, esc_attr};
use gridcraft_core::{CellRef, DateSystem, MAX_COLS, MAX_ROWS, RangeRef, Value, date};
use gridcraft_formula::{BinOp, Expr, SheetSel};
use gridcraft_model::{CalcMode, Cell, LineInfo, Orientation, PageOrder, PrintSettings, Sheet, StyleId, Table, Visibility, Workbook, paper};

use super::numfmt::Kind;
use super::{DYNAMIC, NAMESPACE, formula, numfmt, style};
use crate::array_formula::{Export, NameCache};
use crate::xml::num;
use crate::{FunctionInfo, IoError};

/// What a number format shows a value as, for the text beside each stored value.
pub type Shown<'a> = &'a dyn Fn(&Value, &str) -> String;

const XML: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n";

/// What `wb` holds that an .ods file written by [`write_ods`] doesn't.
pub fn ods_omissions(wb: &Workbook) -> Vec<&'static str> {
    let any = |f: &dyn Fn(&Sheet) -> bool| wb.sheets.iter().any(|s| f(s));
    let mut out = Vec::new();
    let mut note = |on: bool, what: &'static str| {
        if on {
            out.push(what);
        }
    };
    note(any(&|s| !s.charts.is_empty()) || wb.preserved.as_ref().is_some_and(|p| !p.sheets.is_empty()), "charts");
    note(any(&|s| !s.images.is_empty() || !s.shapes.is_empty() || !s.cell_pictures.is_empty()), "pictures and drawings");
    note(any(&|s| !s.cond_formats.is_empty()), "conditional formatting");
    note(any(&|s| !s.validations.is_empty()), "data validation");
    note(any(&|s| !s.pivots.is_empty()), "PivotTables");
    note(any(&|s| !s.tables.is_empty()), "table styles");
    note(any(&|s| s.autofilter.as_ref().is_some_and(|f| !f.criteria.is_empty()) || s.tables.iter().any(|t| !t.filter.is_empty())), "filter criteria");
    note(any(&|s| !s.sparklines.is_empty()), "sparklines");
    note(any(&|s| !s.slicers.is_empty() || !s.controls.is_empty()), "slicers and form controls");
    note(any(&|s| !s.edit_ranges.is_empty()), "ranges that stay editable on a protected sheet");
    note(any(&|s| s.comments.values().any(|c| !c.replies.is_empty() || !c.other_threads.is_empty())), "comment threads");
    note(wb.vba_project.is_some() || !wb.macros.is_empty() || !wb.macros_unread.is_empty(), "macros");
    out
}

/// Encodes `wb` as an .ods package. `shown` gives the text a value shows under a number format.
pub fn write_ods(wb: &Workbook, functions: FunctionInfo, shown: Shown<'_>) -> Result<Vec<u8>, IoError> {
    let mut w = Writer { wb, functions, shown, styles: Automatic::default(), names: NameCache::default(), filters: String::new() };
    let mut body = String::new();
    for (i, sheet) in wb.sheets.iter().enumerate() {
        w.table(&mut body, i, sheet);
    }
    let mut package = PackageWriter::new(mime::SPREADSHEET);
    package.file("content.xml", "text/xml", w.content(&body).as_bytes());
    package.file("styles.xml", "text/xml", styles_part(wb).as_bytes());
    package.file("meta.xml", "text/xml", meta_part(wb).as_bytes());
    package.file("settings.xml", "text/xml", settings_part(wb).as_bytes());
    package.finish().map_err(|e| IoError::Zip(e.to_string()))
}

fn root(name: &str) -> String {
    let mut s = format!("{XML}<office:{name}");
    for (prefix, uri) in craft_odf::NAMESPACES.iter().filter(|(p, _)| {
        matches!(
            *p,
            "office"
                | "style"
                | "text"
                | "table"
                | "draw"
                | "fo"
                | "xlink"
                | "dc"
                | "meta"
                | "number"
                | "svg"
                | "config"
                | "of"
                | "ooo"
                | "calcext"
                | "loext"
        )
    }) {
        let _ = write!(s, " xmlns:{prefix}=\"{uri}\"");
    }
    let _ = write!(s, " xmlns:msoxl=\"http://schemas.microsoft.com/office/excel/formula\" xmlns:gridcraft=\"{NAMESPACE}\" office:version=\"1.3\">");
    s
}

/// The automatic styles of the content, each written once.
#[derive(Default)]
struct Automatic {
    xml: String,
    known: HashMap<String, String>,
    cells: HashMap<StyleId, Option<String>>,
    formats: HashMap<String, (String, Kind)>,
    fonts: BTreeSet<String>,
}

impl Automatic {
    /// The style of `family` with these properties.
    fn line(&mut self, family: &str, prefix: &str, body: String) -> String {
        if let Some(name) = self.known.get(&body) {
            return name.clone();
        }
        let name = format!("{prefix}{}", self.known.len() + 1);
        let _ = write!(self.xml, "<style:style style:name=\"{name}\" style:family=\"{family}\"{body}</style:style>");
        self.known.insert(body, name.clone());
        name
    }

    /// The data style of a format code, and what it shows a number as.
    fn format(&mut self, code: &str) -> (Option<String>, Kind) {
        if code.eq_ignore_ascii_case("general") || code.is_empty() || code == "checkbox" {
            return (None, Kind::Number);
        }
        if let Some((name, kind)) = self.formats.get(code) {
            return (Some(name.clone()), *kind);
        }
        let name = format!("N{}", self.formats.len() + 100);
        let kind = numfmt::write(&mut self.xml, &name, code);
        self.formats.insert(code.to_string(), (name.clone(), kind));
        (Some(name), kind)
    }

    /// The cell style of `id`; `None` for the document's default.
    fn cell(&mut self, wb: &Workbook, id: StyleId) -> Option<String> {
        if id == StyleId::DEFAULT {
            return None;
        }
        if let Some(name) = self.cells.get(&id) {
            return name.clone();
        }
        let s = wb.styles.get(id);
        self.fonts.insert(s.font.name.clone());
        let (format, _) = self.format(s.num_fmt.as_str());
        let name = format!("ce{}", id.0);
        let _ = write!(self.xml, "<style:style style:name=\"{name}\" style:family=\"table-cell\" style:parent-style-name=\"Default\"");
        if let Some(f) = format {
            let _ = write!(self.xml, " style:data-style-name=\"{f}\"");
        }
        self.xml.push('>');
        style::write(&mut self.xml, s, Some(wb.styles.get(StyleId::DEFAULT)), &wb.theme);
        self.xml.push_str("</style:style>");
        self.cells.insert(id, Some(name.clone()));
        Some(name)
    }
}

/// What stands in one cell of a row being written.
#[derive(Default, Clone, Copy)]
struct Item<'a> {
    cell: Option<&'a Cell>,
    /// A value a formula elsewhere spilled here.
    spilled: Option<&'a Value>,
    /// The merged range this is the first cell of.
    merged: Option<RangeRef>,
}

struct Writer<'a> {
    wb: &'a Workbook,
    functions: FunctionInfo,
    shown: Shown<'a>,
    styles: Automatic,
    names: NameCache,
    /// The `table:database-range`s that give ranges their filter buttons.
    filters: String,
}

fn points(px: f32) -> String {
    format!("{}pt", num((f64::from(px) * 0.75 * 1000.0).round() / 1000.0))
}

fn repeated(what: &str, n: u32) -> String {
    if n > 1 { format!(" table:number-{what}-repeated=\"{n}\"") } else { String::new() }
}

/// `r` on `sheet` as a cell range address.
fn address(sheet: &str, r: RangeRef) -> String {
    let quoted = format!("'{}'", sheet.replace('\'', "''"));
    format!("{quoted}.{}:{quoted}.{}", r.start.a1(), r.end.a1())
}

/// Opens and closes the groups and the title element around a run of rows or columns.
struct Groups {
    what: &'static str,
    level: u8,
    title: bool,
}

impl Groups {
    fn go(&mut self, out: &mut String, level: u8, hidden: bool, title: bool) {
        if self.title && (!title || level != self.level) {
            let _ = write!(out, "</table:table-header-{}s>", self.what);
            self.title = false;
        }
        while self.level > level {
            let _ = write!(out, "</table:table-{}-group>", self.what);
            self.level -= 1;
        }
        while self.level < level {
            let _ = write!(out, "<table:table-{}-group{}>", self.what, if hidden { " table:display=\"false\"" } else { "" });
            self.level += 1;
        }
        if title && !self.title {
            let _ = write!(out, "<table:table-header-{}s>", self.what);
            self.title = true;
        }
    }
}

/// The first line of each stretch of alike lines: 0, `limit`, and wherever something changes.
fn cuts(limit: u32, lines: impl Iterator<Item = u32>, title: Option<(u32, u32)>) -> BTreeSet<u32> {
    let mut out = BTreeSet::from([0, limit]);
    out.extend(lines.flat_map(|l| [l, l.saturating_add(1)]).filter(|l| *l < limit));
    if let Some((a, b)) = title {
        out.extend([a, b.saturating_add(1)].into_iter().filter(|l| *l < limit));
    }
    out
}

fn pairs(cuts: &BTreeSet<u32>) -> impl Iterator<Item = (u32, u32)> + '_ {
    cuts.iter().zip(cuts.iter().skip(1)).map(|(a, b)| (*a, *b))
}

impl Writer<'_> {
    fn table(&mut self, out: &mut String, index: usize, sheet: &Sheet) {
        let p = &sheet.print;
        let table_style = {
            let mut s = format!(" style:master-page-name=\"Page{}\"><style:table-properties", index + 1);
            let _ = write!(s, " table:display=\"{}\"", sheet.visibility == Visibility::Visible);
            let _ = write!(s, " style:writing-mode=\"{}\"", if sheet.right_to_left { "rl-tb" } else { "lr-tb" });
            if let Some(c) = sheet.tab_color.and_then(|c| c.hex(&self.wb.theme)) {
                let _ = write!(s, " table:tab-color=\"{}\"", c.to_ascii_lowercase());
            }
            s.push_str("/>");
            self.styles.line("table", "ta", s)
        };
        let _ = write!(out, "<table:table table:name=\"{}\" table:style-name=\"{table_style}\"", esc_attr(&sheet.name));
        if p.excluded {
            out.push_str(" table:print=\"false\"");
        }
        if let Some(area) = p.print_area {
            let _ = write!(out, " table:print-ranges=\"{}\"", esc_attr(&address(&sheet.name, area)));
        }
        if let Some(protection) = &sheet.protection {
            out.push_str(" table:protected=\"true\"");
            out.push_str(&protection_key(protection.password.as_ref()));
        }
        out.push('>');
        if let Some(p) = &sheet.protection {
            let _ = write!(
                out,
                "<loext:table-protection loext:select-protected-cells=\"{}\" loext:select-unprotected-cells=\"{}\" loext:insert-columns=\"{}\" loext:insert-rows=\"{}\" loext:delete-columns=\"{}\" loext:delete-rows=\"{}\"/>",
                p.select_locked, p.select_unlocked, p.insert_columns, p.insert_rows, p.delete_columns, p.delete_rows
            );
        }
        self.columns(out, sheet);
        self.rows(out, index, sheet);
        self.named(out, Some(index), &sheet.name);
        out.push_str("</table:table>");
        for (i, range) in sheet.autofilter.iter().map(|f| f.range).chain(sheet.tables.iter().filter(|t| t.filter_button).map(filtered)).enumerate() {
            // The name office suites give a filter that belongs to a sheet rather than a named range.
            let _ = write!(
                self.filters,
                "<table:database-range table:name=\"__Anonymous_Sheet_DB__{}\" table:target-range-address=\"{}\" table:display-filter-buttons=\"true\"/>",
                if i == 0 { index.to_string() } else { format!("{index}_{i}") },
                esc_attr(&address(&sheet.name, range))
            );
        }
    }

    fn columns(&mut self, out: &mut String, sheet: &Sheet) {
        let breaks: BTreeSet<u32> = sheet.print.col_breaks.iter().copied().collect();
        let title = sheet.print.title_cols;
        let plain = LineInfo::default();
        let mut groups = Groups { what: "column", level: 0, title: false };
        // Alike neighbours are one element.
        let mut run: Option<(u32, u32, &LineInfo, bool)> = None;
        let mut runs = Vec::new();
        for (a, b) in pairs(&cuts(MAX_COLS, sheet.cols.keys().copied().chain(breaks.iter().copied()), title)) {
            let info = sheet.cols.get(&a).unwrap_or(&plain);
            let is_title = title.is_some_and(|(x, y)| (x..=y).contains(&a));
            match &mut run {
                Some((start, end, i, t)) if *i == info && *t == is_title && !breaks.contains(&a) && !breaks.contains(start) => *end = b,
                _ => runs.extend(run.replace((a, b, info, is_title))),
            }
        }
        runs.extend(run);
        for (a, b, info, is_title) in runs {
            let mut s = String::from("><style:table-column-properties");
            if breaks.contains(&a) {
                s.push_str(" fo:break-before=\"page\"");
            }
            let _ = write!(s, " style:column-width=\"{}\"/>", points(info.size.unwrap_or(sheet.default_col_width)));
            let name = self.styles.line("table-column", "co", s);
            groups.go(out, info.outline.min(7), info.hidden, is_title);
            let _ = write!(out, "<table:table-column table:style-name=\"{name}\"{}", repeated("columns", b - a));
            if info.hidden {
                out.push_str(" table:visibility=\"collapse\"");
            }
            let cell = info.style.and_then(|id| self.styles.cell(self.wb, id)).unwrap_or_else(|| "Default".into());
            let _ = write!(out, " table:default-cell-style-name=\"{cell}\"/>");
        }
        groups.go(out, 0, false, false);
    }

    fn rows(&mut self, out: &mut String, index: usize, sheet: &Sheet) {
        // Everything that makes a row unlike its neighbours.
        let mut own: BTreeSet<u32> = sheet.rows.keys().copied().collect();
        own.extend(sheet.cells.iter().map(|(at, _)| at.row));
        own.extend(sheet.spill.keys().map(|at| at.row));
        own.extend(sheet.comments.keys().map(|at| at.row));
        own.extend(sheet.hyperlinks.keys().map(|at| at.row));
        own.extend(sheet.print.row_breaks.iter().copied());
        own.extend(sheet.merges.iter().map(|m| m.start.row));
        let title = sheet.print.title_rows;
        let mut cuts = cuts(MAX_ROWS, own.into_iter(), title);
        cuts.extend(sheet.merges.iter().map(|m| m.end.row.saturating_add(1)).filter(|r| *r < MAX_ROWS));

        let mut merges: Vec<RangeRef> = sheet.merges.clone();
        merges.sort_by_key(|m| m.start.row);
        let mut waiting = merges.into_iter().peekable();
        let mut open: Vec<RangeRef> = Vec::new();
        let plain = LineInfo::default();
        let mut groups = Groups { what: "row", level: 0, title: false };
        for (a, b) in pairs(&cuts) {
            open.retain(|m| m.end.row >= a);
            while let Some(m) = waiting.next_if(|m| m.start.row <= a) {
                open.push(m);
            }
            let info = sheet.rows.get(&a).unwrap_or(&plain);
            let mut s = String::from("><style:table-row-properties");
            if sheet.print.row_breaks.contains(&a) {
                s.push_str(" fo:break-before=\"page\"");
            }
            let height = points(info.size.unwrap_or(sheet.default_row_height));
            let _ = write!(s, " style:row-height=\"{height}\" style:use-optimal-row-height=\"{}\"/>", !(info.custom && info.size.is_some()));
            let name = self.styles.line("table-row", "ro", s);
            groups.go(out, info.outline.min(7), info.hidden, title.is_some_and(|(x, y)| (x..=y).contains(&a)));
            let _ = write!(out, "<table:table-row table:style-name=\"{name}\"{}", repeated("rows", b - a));
            if info.hidden {
                out.push_str(if sheet.is_row_filtered(a) { " table:visibility=\"filter\"" } else { " table:visibility=\"collapse\"" });
            }
            out.push('>');
            self.cells(out, index, sheet, a, &open);
            out.push_str("</table:table-row>");
        }
        groups.go(out, 0, false, false);
    }

    fn cells(&mut self, out: &mut String, index: usize, sheet: &Sheet, row: u32, merges: &[RangeRef]) {
        let at = |col| CellRef::new(row, col);
        let across = at(0)..=at(MAX_COLS - 1);
        let mut items: BTreeMap<u32, Item<'_>> = BTreeMap::new();
        for (c, cell) in sheet.cells.row(row, 0, MAX_COLS - 1) {
            items.entry(c).or_default().cell = Some(cell);
        }
        for (c, v) in sheet.spill.range(across.clone()) {
            items.entry(c.col).or_default().spilled = Some(v);
        }
        for c in sheet.comments.range(across.clone()).map(|(c, _)| c).chain(sheet.hyperlinks.range(across).map(|(c, _)| c)) {
            items.entry(c.col).or_default();
        }
        let mut covered: Vec<(u32, u32)> = Vec::new();
        for m in merges {
            let first = if m.start.row == row {
                items.entry(m.start.col).or_default().merged = Some(*m);
                m.start.col + 1
            } else {
                m.start.col
            };
            covered.push((first, m.end.col + 1));
        }
        let row_style = sheet.rows.get(&row).and_then(|r| r.style);
        let mut cuts: BTreeSet<u32> = items.keys().flat_map(|c| [*c, c + 1]).chain(covered.iter().flat_map(|(a, b)| [*a, *b])).collect();
        cuts.insert(0);
        cuts.insert(if row_style.is_some() { MAX_COLS } else { 1 });
        for (a, b) in pairs(&cuts) {
            let tag = if covered.iter().any(|(x, y)| (*x..*y).contains(&a)) { "table:covered-table-cell" } else { "table:table-cell" };
            match items.get(&a) {
                Some(item) => self.cell(out, tag, index, sheet, at(a), *item),
                None => {
                    let _ = write!(out, "<{tag}{}", repeated("columns", b - a));
                    if let Some(name) = row_style.and_then(|id| self.styles.cell(self.wb, id)) {
                        let _ = write!(out, " table:style-name=\"{name}\"");
                    }
                    out.push_str("/>");
                }
            }
        }
    }

    fn cell(&mut self, out: &mut String, tag: &str, index: usize, sheet: &Sheet, at: CellRef, item: Item<'_>) {
        let id = item.cell.map_or_else(|| sheet.inherited_style_id(at), |c| c.style);
        let name = self.styles.cell(self.wb, id).unwrap_or_else(|| "Default".into());
        let _ = write!(out, "<{tag} table:style-name=\"{name}\"");
        if let Some(m) = item.merged {
            let _ = write!(out, " table:number-columns-spanned=\"{}\" table:number-rows-spanned=\"{}\"", m.width(), m.height());
        }
        if let Some(cell) = item.cell {
            self.formula(out, index, sheet, at, cell);
        }
        let empty = Value::Empty;
        let value = item.spilled.or(item.cell.map(|c| &c.value)).unwrap_or(&empty);
        // An array kept as a value shows its first one.
        let value = if let Value::Array(a) = value { a.data.first().unwrap_or(&empty) } else { value };
        let code = self.wb.styles.get(id).num_fmt.as_str();
        let calculated = item.cell.is_some_and(|c| c.formula.is_some());
        let text = self.value(out, value, code, calculated);
        out.push('>');
        if let Some(note) = sheet.comments.get(&at) {
            let _ = write!(out, "<office:annotation office:display=\"{}\">", note.visible);
            if !note.author.is_empty() {
                let _ = write!(out, "<dc:creator>{}</dc:creator>", esc(&note.author));
            }
            if let Some(date) = note.dates.first().filter(|d| !d.is_empty()) {
                let _ = write!(out, "<dc:date>{}</dc:date>", esc(date));
            }
            paragraphs(out, &note.text, None);
            for (who, said) in &note.replies {
                paragraphs(out, &format!("{who}: {said}"), None);
            }
            out.push_str("</office:annotation>");
        }
        let link = sheet.hyperlinks.get(&at).map(|l| if l.external { l.target.clone() } else { link_to_odf(&l.target) });
        if let Some(text) = text {
            paragraphs(out, &text, link.as_deref());
        }
        let _ = write!(out, "</{tag}>");
    }

    /// The attributes of the cell's formula, if it has one.
    fn formula(&mut self, out: &mut String, index: usize, sheet: &Sheet, at: CellRef, cell: &Cell) {
        if let Some(py) = &cell.py {
            let _ = write!(out, " table:formula=\"{}\"", esc_attr(&format!("msoxl:={}", py.to_formula().trim_start_matches('='))));
            return;
        }
        let Some(f) = &cell.formula else { return };
        let spill = sheet.spill_ranges.get(&at).copied();
        let mut array = f.array.or(spill);
        let mut expr = f.expr();
        if array.is_none() {
            // OpenFormula, like files from before dynamic arrays, takes one value from a range
            // where one is due: `@` goes without saying, and what isn't meant so is a matrix.
            match crate::array_formula::export(self.wb, index, at, f, self.functions, &mut self.names) {
                Export::Unchanged => {}
                Export::Legacy(e) => expr = Some(e),
                Export::Dynamic => array = Some(RangeRef::cell(at)),
            }
        }
        let text = match &expr {
            Some(e) => {
                let plain = plain_references(e, self.wb, index, at);
                formula::write(plain.as_ref().unwrap_or(e), &crate::fmla::text_to_file(&gridcraft_formula::print(e)))
            }
            None => format!("msoxl:={}", f.text),
        };
        if let Some(r) = array {
            let _ = write!(out, " table:number-matrix-columns-spanned=\"{}\" table:number-matrix-rows-spanned=\"{}\"", r.width(), r.height());
            if f.array.is_none() {
                let _ = write!(out, " {DYNAMIC}=\"true\"");
            }
        }
        let _ = write!(out, " table:formula=\"{}\"", esc_attr(&text));
    }

    /// The attributes of a cell's value; returns the text to show for it.
    fn value(&mut self, out: &mut String, value: &Value, code: &str, calculated: bool) -> Option<String> {
        let shown = || (self.shown)(value, code);
        match value {
            Value::Empty | Value::Array(_) => None,
            Value::Number(n) => {
                let (_, kind) = self.styles.format(code);
                let date = (kind == Kind::Date).then(|| iso_date(*n, self.wb.date_system)).flatten();
                let time = (kind == Kind::Time).then(|| iso_duration(*n)).flatten();
                let _ = match (date, time, kind) {
                    (Some(d), _, _) => write!(out, " office:value-type=\"date\" office:date-value=\"{d}\""),
                    (_, Some(t), _) => write!(out, " office:value-type=\"time\" office:time-value=\"{t}\""),
                    (_, _, Kind::Percentage) => write!(out, " office:value-type=\"percentage\" office:value=\"{}\"", num(*n)),
                    (_, _, Kind::Currency) => write!(out, " office:value-type=\"currency\" office:value=\"{}\"", num(*n)),
                    _ => write!(out, " office:value-type=\"float\" office:value=\"{}\"", num(*n)),
                };
                Some(shown())
            }
            Value::Bool(b) => {
                let _ = write!(out, " office:value-type=\"boolean\" office:boolean-value=\"{b}\"");
                Some(shown())
            }
            Value::Text(t) => {
                out.push_str(" office:value-type=\"string\"");
                if calculated {
                    let _ = write!(out, " office:string-value=\"{}\"", esc_attr(t));
                }
                Some(t.to_string())
            }
            Value::Error(e) => {
                if !calculated {
                    let _ = write!(out, " table:formula=\"of:={}\"", e.as_str());
                }
                out.push_str(" office:value-type=\"string\" office:string-value=\"\" calcext:value-type=\"error\"");
                Some(e.as_str().to_string())
            }
        }
    }

    /// The names of the workbook, or of the sheet `scope`. `sheet` is where their relative
    /// references are counted from.
    fn named(&mut self, out: &mut String, scope: Option<usize>, sheet: &str) {
        let mut all = String::new();
        for (i, n) in self.wb.names.iter().enumerate().filter(|(_, n)| n.scope == scope) {
            let text = match self.wb.names.parsed(i) {
                Some(e) => {
                    let mut e = e.as_ref().clone();
                    // A union needs parentheses to be read back as one.
                    if matches!(e, Expr::Binary(BinOp::Union, ..)) {
                        e = Expr::Paren(Box::new(e));
                    }
                    let plain = plain_references(&e, self.wb, scope.unwrap_or(0), CellRef::new(0, 0));
                    formula::write(plain.as_ref().unwrap_or(&e), &crate::fmla::text_to_file(&n.formula))
                }
                None => format!("msoxl:={}", n.formula),
            };
            let _ = write!(
                all,
                "<table:named-expression table:name=\"{}\" table:base-cell-address=\"$'{}'.$A$1\" table:expression=\"{}\"{}/>",
                esc_attr(&n.name),
                esc_attr(&sheet.replace('\'', "''")),
                esc_attr(&text),
                if n.hidden { " loext:hidden=\"true\"" } else { "" }
            );
        }
        if !all.is_empty() {
            let _ = write!(out, "<table:named-expressions>{all}</table:named-expressions>");
        }
    }

    fn content(mut self, body: &str) -> String {
        let mut names = String::new();
        let first = self.wb.sheets.first().map(|s| s.name.clone()).unwrap_or_default();
        self.named(&mut names, None, &first);
        let mut s = root("document-content");
        s.push_str(&font_faces(self.styles.fonts.iter()));
        let _ = write!(s, "<office:automatic-styles>{}</office:automatic-styles><office:body><office:spreadsheet", self.styles.xml);
        if self.wb.protected_structure {
            s.push_str(" table:structure-protected=\"true\"");
            s.push_str(&protection_key(self.wb.structure_password.as_ref()));
        }
        let calc = &self.wb.calc;
        // What Excel's functions do: a criterion is the whole cell and takes wildcards.
        let _ = write!(
            s,
            "><table:calculation-settings table:case-sensitive=\"false\" table:automatic-find-labels=\"false\" table:use-regular-expressions=\"false\" table:use-wildcards=\"true\" table:precision-as-shown=\"{}\"><table:null-date table:date-value=\"{}\"/><table:iteration table:status=\"{}\" table:steps=\"{}\" table:maximum-difference=\"{}\"/></table:calculation-settings>",
            calc.precision_as_displayed,
            if self.wb.date_system == DateSystem::D1904 { "1904-01-01" } else { "1899-12-30" },
            if calc.iterative { "enable" } else { "disable" },
            calc.max_iterations,
            num(calc.max_change)
        );
        s.push_str(body);
        s.push_str(&names);
        if !self.filters.is_empty() {
            let _ = write!(s, "<table:database-ranges>{}</table:database-ranges>", self.filters);
        }
        s.push_str("</office:spreadsheet></office:body></office:document-content>");
        s
    }
}

fn protection_key(password: Option<&gridcraft_model::PasswordHash>) -> String {
    password.and_then(|p| p.odf_key()).map_or_else(String::new, |key| {
        format!(" table:protection-key=\"{}\" table:protection-key-digest-algorithm=\"http://www.w3.org/2001/04/xmlenc#sha256\"", esc_attr(key))
    })
}

fn font_faces<'a>(names: impl Iterator<Item = &'a String>) -> String {
    let mut s = String::from("<office:font-face-decls>");
    for n in names {
        let family = if n.contains(' ') { format!("'{n}'") } else { n.clone() };
        let _ = write!(s, "<style:font-face style:name=\"{}\" svg:font-family=\"{}\"/>", esc_attr(n), esc_attr(&family));
    }
    s.push_str("</office:font-face-decls>");
    s
}

/// `text` as paragraphs, one a line. ODF joins white space, so runs of it are elements.
fn paragraphs(out: &mut String, text: &str, link: Option<&str>) {
    for line in text.split('\n') {
        out.push_str("<text:p>");
        if let Some(l) = link {
            let _ = write!(out, "<text:a xlink:href=\"{}\" xlink:type=\"simple\">", esc_attr(l));
        }
        let mut plain = String::new();
        let mut spaces = 0usize;
        let mut at_start = true;
        let mut chars = line.trim_end_matches('\r').chars().peekable();
        while let Some(c) = chars.next() {
            if c == ' ' {
                spaces += 1;
                if chars.peek() == Some(&' ') {
                    continue;
                }
                // One space between words is a space; the rest, and those at the ends, are not.
                let bare = usize::from(!at_start && chars.peek().is_some_and(|c| *c != '\t'));
                if bare == 1 {
                    plain.push(' ');
                }
                if spaces > bare {
                    out.push_str(&esc(&plain));
                    plain.clear();
                    let _ = write!(out, "<text:s text:c=\"{}\"/>", spaces - bare);
                }
                spaces = 0;
            } else if c == '\t' {
                out.push_str(&esc(&plain));
                plain.clear();
                out.push_str("<text:tab/>");
            } else {
                plain.push(c);
            }
            at_start = c == '\t';
        }
        out.push_str(&esc(&plain));
        if link.is_some() {
            out.push_str("</text:a>");
        }
        out.push_str("</text:p>");
    }
}

/// A place in the workbook (`Sheet2!A1`, or a name) as a link's address.
fn link_to_odf(target: &str) -> String {
    match gridcraft_formula::parse(target) {
        Ok(Expr::Ref(r)) => format!("#{}", formula::reference(&r)),
        _ => format!("#{target}"),
    }
}

/// `e` with each table reference (`Sales[Total]`) as the cells it stands for from the cell
/// `at`, which every application reads. `None` when there are none, or one can't be told.
fn plain_references(e: &Expr, wb: &Workbook, sheet: usize, at: CellRef) -> Option<Expr> {
    let mut found = false;
    let mut failed = false;
    e.walk(&mut |x| found |= matches!(x, Expr::Struct(_)));
    if !found {
        return None;
    }
    let out = e.clone().map(&mut |x| match x {
        Expr::Struct(s) => match table_cells(&s, wb, sheet, at) {
            Some(r) => Expr::Ref(r),
            None => {
                failed = true;
                Expr::Struct(s)
            }
        },
        other => other,
    });
    (!failed).then_some(out)
}

fn table_cells(s: &gridcraft_formula::StructRef, wb: &Workbook, sheet: usize, at: CellRef) -> Option<gridcraft_formula::Reference> {
    use gridcraft_formula::{Anchor, RefKind, Reference, StructItem};
    let (index, table): (usize, &Table) = if s.table.is_empty() {
        (sheet, wb.sheet(sheet)?.table_at(at)?)
    } else {
        let (i, t) = wb.table(&s.table)?;
        (i, wb.sheet(i)?.tables.get(t)?)
    };
    let column = |name: &Option<String>| match name {
        Some(n) => table.columns.iter().position(|c| gridcraft_formula::same_name(&c.name, n)).and_then(|i| u32::try_from(i).ok()).map(Some),
        None => Some(None),
    };
    let r = table.range;
    let first = column(&s.col_start)?;
    let last = column(&s.col_end)?.or(first);
    let cols = (r.start.col + first.unwrap_or(0), last.map_or(r.end.col, |l| r.start.col + l));
    let data = table.data_range()?;
    let header = table.header_row.then_some((r.start.row, r.start.row));
    let totals = table.totals_row.then_some((r.end.row, r.end.row));
    let body = (data.start.row, data.end.row);
    let one = |i: &StructItem| match i {
        StructItem::All => Some((r.start.row, r.end.row)),
        StructItem::Data => Some(body),
        StructItem::Headers => header,
        StructItem::Totals => totals,
        StructItem::ThisRow => (index == sheet && (body.0..=body.1).contains(&at.row)).then_some((at.row, at.row)),
    };
    let rows = match s.specifiers.as_slice() {
        [] => body,
        items => {
            let spans: Vec<(u32, u32)> = items.iter().map(one).collect::<Option<_>>()?;
            (spans.iter().map(|s| s.0).min()?, spans.iter().map(|s| s.1).max()?)
        }
    };
    let row_abs = !s.specifiers.contains(&StructItem::ThisRow);
    let anchor = |row, col| Anchor { row, col, row_abs, col_abs: true };
    let (a, b) = (anchor(rows.0, cols.0), anchor(rows.1, cols.1));
    let sel = if index == sheet { SheetSel::Current } else { SheetSel::Named(wb.sheet(index)?.name.clone()) };
    Some(Reference { sheet: sel, kind: if a == b { RefKind::Cell(a) } else { RefKind::Range(a, b) } })
}

/// A serial number as an ISO 8601 date, with a time when it has one. `None` outside the calendar
/// both applications share.
fn iso_date(serial: f64, system: DateSystem) -> Option<String> {
    let serial = if system == DateSystem::D1904 { serial + 1462.0 } else { serial };
    // Below 1, and on the 29 February 1900 that never was, there is no such date.
    if !(1.0..2_958_466.0).contains(&serial) || serial.floor() == 60.0 {
        return None;
    }
    // Nanoseconds are finer than a serial number holds.
    let day = serial.floor();
    let nanos = ((serial - day) * 86_400e9).round() as u64;
    let (day, nanos) = if nanos >= 86_400_000_000_000 { (day + 1.0, 0) } else { (day, nanos) };
    let shift = if day < 60.0 { 25_568 } else { 25_569 };
    let (y, m, d) = date::civil_from_days(day as i64 - shift);
    let mut s = format!("{y:04}-{m:02}-{d:02}");
    if nanos > 0 {
        let secs = nanos / 1_000_000_000;
        let _ = write!(s, "T{:02}:{:02}:{}", secs / 3600, secs / 60 % 60, seconds(nanos % 60_000_000_000));
    }
    Some(s)
}

/// Nanoseconds within a minute as `SS` or `SS.fff`.
fn seconds(nanos: u64) -> String {
    let (s, frac) = (nanos / 1_000_000_000, nanos % 1_000_000_000);
    if frac == 0 { format!("{s:02}") } else { format!("{s:02}.{}", format!("{frac:09}").trim_end_matches('0')) }
}

/// Days as an ISO 8601 duration. `None` past what an application reads.
fn iso_duration(days: f64) -> Option<String> {
    if days.abs() > 2_900_000.0 {
        return None;
    }
    let nanos = (days.abs() * 86_400e9).round() as u64;
    let secs = nanos / 1_000_000_000;
    let sign = if days < 0.0 { "-" } else { "" };
    Some(format!("{sign}PT{:02}H{:02}M{}S", secs / 3600, secs / 60 % 60, seconds(nanos % 60_000_000_000)))
}

// ------------------------------------------------------------------------------ styles.xml

fn styles_part(wb: &Workbook) -> String {
    let normal = wb.styles.get(StyleId::DEFAULT);
    let mut s = root("document-styles");
    s.push_str(&font_faces(std::iter::once(&normal.font.name)));
    s.push_str("<office:styles>");
    let mut formats = Automatic::default();
    let (format, _) = formats.format(normal.num_fmt.as_str());
    s.push_str(&formats.xml);
    s.push_str("<style:style style:name=\"Default\" style:family=\"table-cell\"");
    if let Some(f) = format {
        let _ = write!(s, " style:data-style-name=\"{f}\"");
    }
    s.push('>');
    style::write(&mut s, normal, None, &wb.theme);
    s.push_str("</style:style></office:styles><office:automatic-styles>");
    for (i, sheet) in wb.sheets.iter().enumerate() {
        page_layout(&mut s, i + 1, &sheet.print);
    }
    s.push_str("</office:automatic-styles><office:master-styles>");
    for (i, sheet) in wb.sheets.iter().enumerate() {
        let n = i + 1;
        let p = &sheet.print;
        let _ = write!(s, "<style:master-page style:name=\"Page{n}\" style:page-layout-name=\"pm{n}\">");
        for (tag, code, on) in [
            ("header", &p.header, !(p.header.is_empty() && p.even_header.is_empty() && p.first_header.is_empty())),
            ("header-left", &p.even_header, p.different_odd_even),
            ("header-first", &p.first_header, p.different_first),
            ("footer", &p.footer, !(p.footer.is_empty() && p.even_footer.is_empty() && p.first_footer.is_empty())),
            ("footer-left", &p.even_footer, p.different_odd_even),
            ("footer-first", &p.first_footer, p.different_first),
        ] {
            if !on {
                let _ = write!(s, "<style:{tag} style:display=\"false\"/>");
                continue;
            }
            let _ = write!(s, "<style:{tag}>");
            header_regions(&mut s, code);
            let _ = write!(s, "</style:{tag}>");
        }
        s.push_str("</style:master-page>");
    }
    s.push_str("</office:master-styles></office:document-styles>");
    s
}

fn page_layout(out: &mut String, n: usize, p: &PrintSettings) {
    let inches = |v: f32| format!("{}in", num((f64::from(v.max(0.0)) * 10_000.0).round() / 10_000.0));
    let [left, right, top, bottom, header, footer] = p.margins;
    let has_header = !p.header.is_empty() || !p.even_header.is_empty() || !p.first_header.is_empty();
    let has_footer = !p.footer.is_empty() || !p.even_footer.is_empty() || !p.first_footer.is_empty();
    let _ = write!(out, "<style:page-layout style:name=\"pm{n}\"><style:page-layout-properties");
    if let Some((w, h)) = paper::size_pt(&p.paper) {
        let (w, h) = if p.orientation == Orientation::Landscape { (h, w) } else { (w, h) };
        let _ = write!(out, " fo:page-width=\"{w}pt\" fo:page-height=\"{h}pt\"");
    }
    let _ = write!(out, " style:print-orientation=\"{}\"", if p.orientation == Orientation::Landscape { "landscape" } else { "portrait" });
    // A header hangs between its own margin and the page's; without one there is only the page's.
    let _ = write!(
        out,
        " fo:margin-left=\"{}\" fo:margin-right=\"{}\" fo:margin-top=\"{}\" fo:margin-bottom=\"{}\"",
        inches(left),
        inches(right),
        inches(if has_header { header.min(top) } else { top }),
        inches(if has_footer { footer.min(bottom) } else { bottom })
    );
    match p.fit_to {
        Some((x, y)) => {
            let _ = write!(out, " style:scale-to-X=\"{x}\" style:scale-to-Y=\"{y}\"");
        }
        None => {
            let _ = write!(out, " style:scale-to=\"{}%\"", p.scale);
        }
    }
    let mut print = String::from("charts drawings objects zero-values");
    for (on, what) in [(p.gridlines, " grid"), (p.headings, " headers")] {
        if on {
            print.push_str(what);
        }
    }
    let centered = match (p.center_h, p.center_v) {
        (true, true) => "both",
        (true, false) => "horizontal",
        (false, true) => "vertical",
        (false, false) => "none",
    };
    let order = if p.page_order == PageOrder::OverThenDown { "ltr" } else { "ttb" };
    let first = p.first_page_number.map_or_else(|| "continue".to_string(), |n| n.to_string());
    let _ = write!(
        out,
        " style:print=\"{print}\" style:table-centering=\"{centered}\" style:print-page-order=\"{order}\" style:first-page-number=\"{first}\"/>"
    );
    for (tag, on, space, side) in [("header", has_header, top - header, "bottom"), ("footer", has_footer, bottom - footer, "top")] {
        if on {
            let _ = write!(
                out,
                "<style:{tag}-style><style:header-footer-properties svg:height=\"{}\" fo:margin-left=\"0in\" fo:margin-right=\"0in\" fo:margin-{side}=\"0in\"/></style:{tag}-style>",
                inches(space)
            );
        }
    }
    out.push_str("</style:page-layout>");
}

/// A header's code (`&LReport&RPage &P`) as its three regions. The text's own formats are left
/// out.
fn header_regions(out: &mut String, code: &str) {
    let mut regions = [String::new(), String::new(), String::new()];
    let mut at = 1usize;
    let mut rest = code;
    while let Some(c) = rest.chars().next() {
        rest = rest.get(c.len_utf8()..).unwrap_or_default();
        let Some(region) = regions.get_mut(at) else { break };
        if c != '&' {
            region.push_str(&if c == '\n' { "</text:p><text:p>".into() } else { esc(c.encode_utf8(&mut [0; 4])) });
            continue;
        }
        let Some(k) = rest.chars().next() else { break };
        rest = rest.get(k.len_utf8()..).unwrap_or_default();
        match k.to_ascii_uppercase() {
            'L' => at = 0,
            'C' => at = 1,
            'R' => at = 2,
            'P' => region.push_str("<text:page-number>1</text:page-number>"),
            'N' => region.push_str("<text:page-count>1</text:page-count>"),
            'D' => region.push_str("<text:date/>"),
            'T' => region.push_str("<text:time/>"),
            'F' => region.push_str("<text:file-name text:display=\"name-and-extension\"/>"),
            'A' => region.push_str("<text:sheet-name/>"),
            '&' => region.push_str("&amp;"),
            '"' => rest = rest.split_once('"').map_or("", |(_, r)| r),
            '0'..='9' => rest = rest.trim_start_matches(|c: char| c.is_ascii_digit()),
            _ => {}
        }
    }
    for (name, text) in ["left", "center", "right"].into_iter().zip(regions) {
        let _ = write!(out, "<style:region-{name}><text:p>{text}</text:p></style:region-{name}>");
    }
}

// ------------------------------------------------------------------- meta.xml, settings.xml

fn meta_part(wb: &Workbook) -> String {
    let p = &wb.props;
    let mut s = root("document-meta");
    s.push_str("<office:meta><meta:generator>GridCraft</meta:generator>");
    let author = if wb.remove_personal_info { "" } else { &p.author };
    let company = if wb.remove_personal_info { "" } else { &p.company };
    for (tag, v) in [
        ("dc:title", p.title.as_str()),
        ("dc:subject", &p.subject),
        ("dc:description", &p.description),
        ("meta:keyword", &p.keywords),
        ("meta:initial-creator", author),
        ("dc:creator", author),
    ] {
        if !v.is_empty() {
            let _ = write!(s, "<{tag}>{}</{tag}>", esc(v));
        }
    }
    if !company.is_empty() {
        let _ = write!(s, "<meta:user-defined meta:name=\"Company\">{}</meta:user-defined>", esc(company));
    }
    s.push_str("</office:meta></office:document-meta>");
    s
}

fn settings_part(wb: &Workbook) -> String {
    fn item(s: &mut String, name: &str, kind: &str, value: &dyn std::fmt::Display) {
        let _ = write!(s, "<config:config-item config:name=\"{name}\" config:type=\"{kind}\">{value}</config:config-item>");
    }
    let mut s = root("document-settings");
    s.push_str("<office:settings><config:config-item-set config:name=\"ooo:view-settings\"><config:config-item-map-indexed config:name=\"Views\"><config:config-item-map-entry>");
    item(&mut s, "ViewId", "string", &"view1");
    s.push_str("<config:config-item-map-named config:name=\"Tables\">");
    for sheet in &wb.sheets {
        let _ = write!(s, "<config:config-item-map-entry config:name=\"{}\">", esc_attr(&sheet.name));
        let (rows, cols) = sheet.freeze.unwrap_or_default();
        let (top, left) = (sheet.view_top_left.row, sheet.view_top_left.col);
        item(&mut s, "CursorPositionX", "int", &sheet.view_active.col);
        item(&mut s, "CursorPositionY", "int", &sheet.view_active.row);
        // 2 is a frozen split; the active pane is the one below and right of it.
        item(&mut s, "HorizontalSplitMode", "short", &if cols > 0 { 2 } else { 0 });
        item(&mut s, "VerticalSplitMode", "short", &if rows > 0 { 2 } else { 0 });
        item(&mut s, "HorizontalSplitPosition", "int", &cols);
        item(&mut s, "VerticalSplitPosition", "int", &rows);
        item(
            &mut s,
            "ActiveSplitRange",
            "short",
            &match (rows > 0, cols > 0) {
                (true, true) => 3,
                (false, true) => 1,
                _ => 2,
            },
        );
        item(&mut s, "PositionLeft", "int", &if cols > 0 { 0 } else { left });
        item(&mut s, "PositionRight", "int", &left.max(cols));
        item(&mut s, "PositionTop", "int", &if rows > 0 { 0 } else { top });
        item(&mut s, "PositionBottom", "int", &top.max(rows));
        item(&mut s, "ZoomType", "short", &0);
        item(&mut s, "ZoomValue", "int", &sheet.zoom);
        item(&mut s, "ShowGrid", "boolean", &sheet.show_gridlines);
        s.push_str("</config:config-item-map-entry>");
    }
    s.push_str("</config:config-item-map-named>");
    let active = wb.active();
    item(&mut s, "ActiveTable", "string", &esc(active.map_or("", |a| a.name.as_str())));
    item(&mut s, "ZoomValue", "int", &active.map_or(100, |a| a.zoom));
    // These hold for every sheet of a view: the active one's.
    item(&mut s, "ShowZeroValues", "boolean", &active.is_none_or(|a| a.show_zeros));
    item(&mut s, "ShowGrid", "boolean", &active.is_none_or(|a| a.show_gridlines));
    item(&mut s, "HasColumnRowHeaders", "boolean", &active.is_none_or(|a| a.show_headings));
    s.push_str("</config:config-item-map-entry></config:config-item-map-indexed></config:config-item-set><config:config-item-set config:name=\"ooo:configuration-settings\">");
    item(&mut s, "AutoCalculate", "boolean", &(wb.calc.mode != CalcMode::Manual));
    s.push_str("</config:config-item-set></office:settings></office:document-settings>");
    s
}

/// The rows of a table its filter works on: all but the totals.
fn filtered(t: &Table) -> RangeRef {
    let last = t.range.end.row.saturating_sub(u32::from(t.totals_row)).max(t.range.start.row);
    RangeRef::new(t.range.start, CellRef::new(last, t.range.end.col))
}
