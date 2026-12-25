//! OpenDocument spreadsheets (ODF 1.3): the cells' values are read by `craft-ods`, and the rest
//! (formulas, formats, rows and columns, names, notes, links, page setup) by the modules here,
//! which also write them.

mod formula;
mod layout;
mod numfmt;
mod page;
mod style;
mod write;

use std::collections::HashMap;
use std::io::{Cursor, Read};
use std::sync::Arc;

use craft_odf::style::Styles;
use craft_odf::units::{length_pt, rgb};
use craft_xml::El;
use gridcraft_core::{CellError, CellRef, DateSystem, MAX_COLS, MAX_ROWS, RangeRef, Value};
use gridcraft_formula::{Anchor, Expr, RefKind, Reference, SheetSel};
use gridcraft_model::{
    AutoFilter, Cell, Color, Comment, CommentThreadUid, DefinedName, Formula, Hyperlink, LineInfo, NumFmt, PasswordHash, Sheet, SheetProtection,
    StyleId, StyleTable, Visibility, Workbook,
};

use crate::package::MAX_ENTRIES;
use crate::read::SheetNames;
use crate::{FunctionInfo, IoError, ReadReport};

pub use write::{Shown, ods_omissions, write_ods};

const MIME: &[u8] = b"application/vnd.oasis.opendocument.spreadsheet";
const MAX_SHEETS: usize = 1024;

/// GridCraft's own attributes, which other applications pass over.
const NAMESPACE: &str = "https://github.com/storytold/gridcraft/ods/1.0";
/// Marks a formula whose result spilled, which ODF can only state as an array over that range.
const DYNAMIC: &str = "gridcraft:dynamic";

/// The most empty cells kept for their format alone, and the most rows and columns kept for theirs.
const MAX_BLANKS: u64 = 400_000;
const MAX_LINES: u32 = 1_200_000;
/// A run of cells this wide that reaches the sheet's edge is the row's format, not its cells'.
const WIDE: u32 = 1024;

/// Reads only the small, exact mimetype entry, including when the ZIP uses compression.
/// Looking at a filename or at arbitrary bytes inside the archive is not sufficient.
pub(crate) fn has_mimetype(bytes: &[u8]) -> bool {
    let Ok(mut zip) = zip::ZipArchive::new(Cursor::new(bytes)) else { return false };
    if zip.len() > MAX_ENTRIES {
        return false;
    }
    let Ok(mut file) = zip.by_name("mimetype") else { return false };
    if file.size() != MIME.len() as u64 {
        return false;
    }
    let mut value = Vec::new();
    (&mut file).take(MIME.len() as u64 + 1).read_to_end(&mut value).is_ok() && value == MIME
}

/// [`read_ods_with`] without the function library's answers.
pub fn read_ods(bytes: &[u8]) -> Result<(Workbook, ReadReport), IoError> {
    read_ods_with(bytes, FunctionInfo::default())
}

/// Reads an .ods workbook. The report's warnings say what the file has that was left out: with
/// none, saving to the same file loses nothing.
pub fn read_ods_with(bytes: &[u8], functions: FunctionInfo) -> Result<(Workbook, ReadReport), IoError> {
    // The exact mimetype, as `sniff` requires: craft-ods alone accepts some near misses.
    if !has_mimetype(bytes) {
        return Err(IoError::Format("missing or invalid ODS mimetype".into()));
    }
    let book = craft_ods::read(bytes, &craft_ods::Options::default()).map_err(map_error)?;
    if book.sheets.is_empty() {
        return Err(IoError::Format("ODS contains no worksheets".into()));
    }
    if book.sheets.len() > MAX_SHEETS {
        return Err(IoError::TooLarge("ODS contains more than 1024 sheets".into()));
    }
    let parts = Parts::read(bytes)?;
    let mut layout = parts.layout;
    let styles = Styles::read(parts.styles.as_ref(), layout.styles.as_ref());

    // `Workbook::new` starts with an empty Sheet1; the ODS tables are the only sheets.
    let mut wb = Workbook::new();
    wb.sheets.clear();
    let normal = styles.style("table-cell", "Default").map(|_| "Default");
    wb.styles = StyleTable::with_default(style::read(&styles, normal));
    calculation(&mut wb, layout.settings.as_ref());
    let mut report = ReadReport::default();

    // Every sheet's name first: formulas on one refer to the others.
    let mut taken = SheetNames::default();
    let mut names: HashMap<String, String> = HashMap::new();
    for (i, src) in book.sheets.iter().enumerate() {
        let mut name = taken.unique(src.name.trim_matches('\''), i);
        if wb.check_sheet_name(&name, None).is_err() {
            name = wb.next_sheet_name();
            taken.insert(&name);
        }
        if name != src.name {
            report.warn("Some ODS sheet names were shortened or renamed to valid, unique XLSX sheet names.");
        }
        names.entry(src.name.clone()).or_insert_with(|| name.clone());
        wb.sheets.push(Arc::new(Sheet::new(name)));
    }

    let mut reader = Reader {
        styles: &styles,
        names,
        ids: HashMap::new(),
        blanks: MAX_BLANKS,
        lines: MAX_LINES,
        unread_formula: false,
        unread_value: false,
        formats_left_out: false,
    };
    let mut legacy = Vec::new();
    for (i, src) in book.sheets.into_iter().enumerate() {
        let table = layout.tables.get_mut(i).map(std::mem::take).unwrap_or_default();
        let mut sheet = Sheet::new(wb.sheet(i).map(|s| s.name.clone()).unwrap_or_default());
        sheet.merges =
            src.merges.iter().map(|m| RangeRef::new(CellRef::new(m.first.row, m.first.col), CellRef::new(m.last.row, m.last.col))).collect();
        reader.lines(&mut wb.styles, &mut sheet, &table);
        legacy.push((i, reader.cells(&mut wb, &mut sheet, src.cells, &table)));
        reader.blanks(&mut wb.styles, &mut sheet, &table, &layout.cell_styles);
        reader.extras(&mut sheet, &table);
        page::read(&mut sheet, &styles, &table);
        if let Some(slot) = wb.sheets.get_mut(i) {
            *slot = Arc::new(sheet);
        }
        reader.defined_names(&mut wb, table.names.as_ref(), Some(i));
    }
    reader.defined_names(&mut wb, layout.names.as_ref(), None);
    reader.filters(&mut wb, layout.filters.as_ref(), &mut layout.lost);
    let attr = |name: &str| layout.attrs.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str());
    wb.protected_structure = attr("table:structure-protected") == Some("true");
    wb.structure_password = password(attr("table:protection-key"), attr("table:protection-key-digest-algorithm"));
    page::settings(&mut wb, parts.settings.as_ref(), &reader.names);
    page::meta(&mut wb, parts.meta.as_ref());
    // A formula that is no matrix takes one value from a range where one is due, like Excel's
    // before dynamic arrays.
    crate::array_formula::apply_legacy(&mut wb, legacy, functions);

    if layout.cell_styles.iter().any(|n| styles.chain("table-cell", n).iter().any(|s| !s.maps.is_empty())) {
        layout.lost.insert("conditional formatting");
    }
    if reader.unread_value {
        report.warn("Some ODS values or formula caches were unsupported or missing; their displayed text (or raw value) was kept as text. A formula without either is marked [Unavailable ODS formula result].");
    }
    if reader.unread_formula {
        report.warn("Some formulas could not be read. Their saved results were kept as values, which will not recalculate.");
    }
    if reader.formats_left_out {
        report.warn("The formats of a very large number of empty cells or rows were left out.");
    }
    if !layout.lost.is_empty() {
        let list = layout.lost.iter().copied().collect::<Vec<_>>().join(", ");
        report.warn(format!("GridCraft does not read these parts of an .ods file: {list}. They are not in this workbook; keep the original file."));
    }
    Ok((wb, report))
}

/// The parts of the package, `content.xml` as its layout.
struct Parts {
    layout: layout::Layout,
    styles: Option<El>,
    settings: Option<El>,
    meta: Option<El>,
}

impl Parts {
    fn read(bytes: &[u8]) -> Result<Parts, IoError> {
        let error = |e: craft_odf::Error| if e.is_limit() { IoError::TooLarge(e.to_string()) } else { IoError::Zip(e.to_string()) };
        let limits = craft_odf::Limits { max_entries: MAX_ENTRIES as u64, max_entry: crate::MAX_PART, ..craft_odf::Limits::DEFAULT };
        let mut package = craft_odf::Package::open(bytes, &limits).map_err(error)?;
        let content = package.read("content.xml").map_err(error)?.unwrap_or_default();
        let layout = layout::read(&content)?;
        drop(content);
        // The other parts only add to the content: a broken one is as good as none.
        let canonical = craft_xml::Canonical::new(craft_odf::NAMESPACES);
        let options = craft_xml::Options { doctype: craft_xml::Doctype::Reject, ..craft_xml::Options::canonical(&canonical) };
        let mut part = |name: &str| package.read(name).ok().flatten().and_then(|xml| options.parse(&xml).ok());
        Ok(Parts { layout, styles: part("styles.xml"), settings: part("settings.xml"), meta: part("meta.xml") })
    }
}

/// `table:calculation-settings`: the first day of the calendar and iteration.
fn calculation(wb: &mut Workbook, settings: Option<&El>) {
    let Some(e) = settings else { return };
    if e.child("table:null-date").and_then(|d| d.attr("table:date-value")).is_some_and(|d| d.starts_with("1904-01-01")) {
        wb.date_system = DateSystem::D1904;
    }
    wb.calc.precision_as_displayed = e.attr("table:precision-as-shown") == Some("true");
    if let Some(i) = e.child("table:iteration") {
        wb.calc.iterative = i.attr("table:status") == Some("enable");
        if let Some(n) = i.attr("table:steps").and_then(|n| n.parse().ok()) {
            wb.calc.set_max_iterations(n);
        }
        if let Some(d) = i.attr("table:maximum-difference").and_then(|d| d.parse::<f64>().ok()).filter(|d| d.is_finite()) {
            wb.calc.set_max_change(d);
        }
    }
}

/// A protection password's digest, when it is in the form GridCraft checks.
fn password(key: Option<&str>, algorithm: Option<&str>) -> Option<PasswordHash> {
    let key = key.filter(|k| !k.is_empty())?;
    algorithm.is_some_and(|a| a.ends_with("#sha256")).then(|| PasswordHash::Sha256Digest(key.to_string()))
}

/// The text of a paragraph, with the spaces, tabs and breaks its elements stand for.
fn paragraph_text(e: &El, out: &mut String) {
    for n in &e.children {
        match n {
            craft_xml::Node::Text(t) | craft_xml::Node::CData(t) => out.push_str(t),
            craft_xml::Node::El(e) => match e.name.as_str() {
                "text:s" => out.push_str(&" ".repeat(e.attr_u32("text:c").unwrap_or(1).min(1000) as usize)),
                "text:tab" => out.push('\t'),
                "text:line-break" => out.push('\n'),
                _ => paragraph_text(e, out),
            },
            _ => {}
        }
    }
}

fn paragraphs_text(e: &El) -> String {
    let lines: Vec<String> = e
        .children("text:p")
        .map(|p| {
            let mut s = String::new();
            paragraph_text(p, &mut s);
            s
        })
        .collect();
    lines.join("\n")
}

/// Shifts the relative parts of a name's formula, stated from `base`, to stand from A1.
fn from_base(e: Expr, base: CellRef) -> Expr {
    let row = |r: u32, abs: bool| if abs { r } else { (r + MAX_ROWS - base.row.min(MAX_ROWS)) % MAX_ROWS };
    let col = |c: u32, abs: bool| if abs { c } else { (c + MAX_COLS - base.col.min(MAX_COLS)) % MAX_COLS };
    let anchor = |a: Anchor| Anchor { row: row(a.row, a.row_abs), col: col(a.col, a.col_abs), ..a };
    e.map(&mut |x| match x {
        Expr::Ref(r) => Expr::Ref(Reference {
            kind: match r.kind {
                RefKind::Cell(a) => RefKind::Cell(anchor(a)),
                RefKind::Range(a, b) => RefKind::Range(anchor(a), anchor(b)),
                RefKind::Rows(a, x, b, y) => RefKind::Rows(row(a, x), x, row(b, y), y),
                RefKind::Cols(a, x, b, y) => RefKind::Cols(col(a, x), x, col(b, y), y),
            },
            ..r
        }),
        other => other,
    })
}

struct Reader<'a> {
    styles: &'a Styles,
    /// A sheet's name in the workbook, by its name in the file.
    names: HashMap<String, String>,
    ids: HashMap<String, StyleId>,
    /// How many more empty cells may be kept for their format.
    blanks: u64,
    /// How many more rows and columns may be kept.
    lines: u32,
    unread_formula: bool,
    unread_value: bool,
    formats_left_out: bool,
}

impl Reader<'_> {
    fn style(&mut self, table: &mut StyleTable, name: &str) -> StyleId {
        if let Some(id) = self.ids.get(name) {
            return *id;
        }
        let id = if self.styles.style("table-cell", name).is_some() { table.intern(style::read(self.styles, Some(name))) } else { StyleId::DEFAULT };
        self.ids.insert(name.to_string(), id);
        id
    }

    fn sheet_name(&self, name: &str) -> String {
        self.names.get(name).cloned().unwrap_or_else(|| name.to_string())
    }

    fn expression(&self, text: &str) -> Option<Expr> {
        formula::read(text, &|n| self.sheet_name(n))
    }

    /// The size a row or column style states, in pixels.
    fn size(&self, family: &str, group: &str, attr: &str, name: Option<&str>) -> Option<f32> {
        let pt = self.styles.resolve(family, name).get(group, attr).and_then(length_pt)?;
        (pt > 0.0).then(|| (pt / 0.75).min(4096.0) as f32)
    }

    /// Widths, heights, hidden and grouped lines, and the formats of whole lines.
    fn lines(&mut self, table: &mut StyleTable, sheet: &mut Sheet, t: &layout::Table) {
        const COLUMN: &str = "style:table-column-properties";
        const ROW: &str = "style:table-row-properties";
        let width = |s: &Self, l: &layout::Line| s.size("table-column", COLUMN, "style:column-width", l.style.as_deref()).map(f32::round);
        // The columns after the last one used are as wide as a new sheet's.
        if let Some(w) = t.cols.last().filter(|l| l.start + l.count == MAX_COLS && !l.hidden).and_then(|l| width(self, l)) {
            sheet.default_col_width = w;
        }
        let mut sizes: HashMap<Option<String>, (Option<f32>, bool, bool)> = HashMap::new();
        for l in &t.cols {
            let size = width(self, l).filter(|w| *w != sheet.default_col_width);
            let info = LineInfo {
                size,
                custom: size.is_some(),
                hidden: l.hidden,
                outline: l.level,
                style: l.cells.as_deref().map(|n| self.style(table, n)).filter(|id| *id != StyleId::DEFAULT),
                ..LineInfo::default()
            };
            if info != LineInfo::default() && self.keeps(l.count) {
                sheet.cols.extend((l.start..l.start + l.count).map(|c| (c, info)));
            }
            if self.breaks("table-column", COLUMN, l) {
                sheet.print.col_breaks.push(l.start);
            }
        }
        let mut height = |s: &Self, l: &layout::Line| {
            *sizes.entry(l.style.clone()).or_insert_with(|| {
                let p = s.styles.resolve("table-row", l.style.as_deref());
                let size = s.size("table-row", ROW, "style:row-height", l.style.as_deref()).map(|h| (h * 100.0).round() / 100.0);
                (size, p.get(ROW, "style:use-optimal-row-height") == Some("false"), s.breaks("table-row", ROW, l))
            })
        };
        if let Some(h) = t.rows.last().filter(|l| l.count > 1 && l.start + l.count == MAX_ROWS && !l.hidden).and_then(|l| height(self, l).0) {
            sheet.default_row_height = h;
        }
        for l in &t.rows {
            let (size, custom, broken) = height(self, l);
            let size = size.filter(|h| custom || *h != sheet.default_row_height);
            let info = LineInfo {
                size,
                custom: custom && size.is_some(),
                hidden: l.hidden,
                outline: l.level,
                style: l.cells.as_deref().map(|n| self.style(table, n)).filter(|id| *id != StyleId::DEFAULT),
                ..LineInfo::default()
            };
            if broken && l.start > 0 {
                sheet.print.row_breaks.push(l.start);
            }
            if info == LineInfo::default() {
                continue;
            }
            if !self.keeps(l.count) {
                continue;
            }
            sheet.rows.extend((l.start..l.start + l.count).map(|r| (r, info)));
        }
        for (lines, closed, limit) in [(&mut sheet.cols, &t.collapsed_cols, MAX_COLS), (&mut sheet.rows, &t.collapsed_rows, MAX_ROWS)] {
            for l in closed.iter().filter(|l| **l < limit) {
                lines.entry(*l).or_default().collapsed = true;
            }
        }
        sheet.print.title_cols = t.title_cols;
        sheet.print.title_rows = t.title_rows;
    }

    /// Whether so many more rows or columns may be kept.
    fn keeps(&mut self, count: u32) -> bool {
        let left = self.lines.checked_sub(count);
        self.formats_left_out |= left.is_none();
        self.lines = left.unwrap_or(self.lines);
        left.is_some()
    }

    fn breaks(&self, family: &str, group: &str, l: &layout::Line) -> bool {
        l.style.as_deref().is_some_and(|n| self.styles.resolve(family, Some(n)).get(group, "fo:break-before") == Some("page"))
    }

    /// The cells that hold something. Returns those with an ordinary formula.
    fn cells(
        &mut self,
        wb: &mut Workbook,
        sheet: &mut Sheet,
        cells: std::collections::BTreeMap<craft_ods::CellRef, craft_ods::Cell>,
        t: &layout::Table,
    ) -> Vec<CellRef> {
        let matrices: HashMap<CellRef, layout::Matrix> = t.matrices.iter().map(|m| (m.range.start, *m)).collect();
        let mut spaced = t.texts.iter().map(|s| (s.range, Arc::<str>::from(s.text.as_str()))).peekable();
        let mut texts: HashMap<CellRef, Arc<str>> = HashMap::new();
        let mut ordinary = Vec::new();
        for (coord, src) in cells {
            let at = CellRef::new(coord.row, coord.col);
            let expr = src.formula.as_deref().map(|f| self.expression(f));
            self.unread_formula |= matches!(expr, Some(None));
            // A constant error is written as a formula, which is all ODF has for one.
            let constant = if let Some(Some(Expr::Error(e))) = &expr { Some(*e) } else { None };
            let formula = expr.flatten().filter(|_| constant.is_none()).map(|e| {
                let mut f = Formula::from_expr(e);
                match matrices.get(&at) {
                    Some(m) if m.dynamic => {
                        f.dynamic = true;
                        if !m.range.is_single() {
                            sheet.spill_ranges.insert(at, m.range);
                        }
                    }
                    Some(m) => f.array = Some(m.range),
                    None => ordinary.push(at),
                }
                Arc::new(f)
            });
            let mut value = constant.map(Value::Error).unwrap_or_else(|| self.value(&src, formula.is_some()));
            // Both run down the sheet, a repeated row's texts first with its first row.
            while let Some((range, text)) = spaced.next_if(|(r, _)| r.start.row <= at.row) {
                texts.extend(range.iter().map(|c| (c, text.clone())));
            }
            if let Some(text) = texts.remove(&at)
                && matches!(value, Value::Text(_))
            {
                value = Value::Text(text);
            }
            if wb.date_system == DateSystem::D1904
                && src.value_type == Some(craft_ods::ValueType::Date)
                && let Value::Number(n) = &mut value
            {
                *n -= 1462.0;
            }
            let mut style = match &src.style {
                Some(name) => self.style(&mut wb.styles, name),
                None => sheet.inherited_style_id(at),
            };
            if let Some(code) = default_format(&src).filter(|_| wb.styles.get(style).num_fmt.is_general()) {
                style = wb.styles.derive(style, |s| s.num_fmt = NumFmt::new(code));
            }
            sheet.set_cell(at, Cell { value, formula, style, py: None });
        }
        // What an array formula shows in the rest of its range is its own, not constants there.
        let mut visits = MAX_BLANKS;
        for m in t.matrices.iter().filter(|m| !m.range.is_single() && matrices.contains_key(&m.range.start)) {
            if sheet.cells.get(m.range.start).is_none_or(|c| c.formula.is_none()) {
                continue;
            }
            let shown: Vec<CellRef> =
                sheet.cells.iter_range(m.range).filter(|(at, c)| *at != m.range.start && c.formula.is_none()).map(|(at, _)| at).collect();
            let Some(left) = visits.checked_sub(shown.len() as u64) else { break };
            visits = left;
            for at in shown {
                let Some(cell) = sheet.remove_cell(at) else { continue };
                if m.dynamic {
                    sheet.spill.insert(at, cell.value);
                }
                if cell.style != sheet.inherited_style_id(at) || !m.dynamic {
                    sheet.set_cell(at, Cell::styled(Value::Empty, cell.style));
                }
            }
        }
        ordinary
    }

    /// A cell's value. One that can't be read (an unparsable number or date) keeps what the cell
    /// showed, else its raw value; a formula that can be calculated needs neither.
    fn value(&mut self, src: &craft_ods::Cell, calculated: bool) -> Value {
        let value = src.value();
        // ODF has no error values: a formula's error is saved as the text it shows.
        if (value.is_none() || src.formula.is_some())
            && let Some(e) = CellError::parse(&src.text)
        {
            return Value::Error(e);
        }
        if let Some(v) = value {
            return map_value(v);
        }
        if calculated {
            return Value::Empty;
        }
        self.unread_value = true;
        let text = if !src.text.is_empty() {
            src.text.as_str()
        } else if let Some(raw) = src.raw.as_deref() {
            raw
        } else if src.formula.is_some() {
            "[Unavailable ODS formula result]"
        } else {
            "[Unsupported ODS value]"
        };
        Value::Text(Arc::from(text))
    }

    /// The formats of empty cells: a cell for each, or the row's when they run to its end.
    fn blanks(&mut self, table: &mut StyleTable, sheet: &mut Sheet, t: &layout::Table, names: &[String]) {
        let lines: HashMap<u32, Option<String>> = t.rows.iter().filter(|l| l.cells.is_some()).map(|l| (l.start, l.cells.clone())).collect();
        let mut runs: Vec<(layout::Styled, Option<StyleId>)> = Vec::new();
        for run in &t.cells {
            let name = run.style.and_then(|i| names.get(i as usize)).or_else(|| lines.get(&run.row).and_then(Option::as_ref));
            runs.push((*run, name.map(|n| self.style(table, n))));
        }
        // Whether the columns of a run give its cells this format already.
        let from_columns = |sheet: &Sheet, run: &layout::Styled, id: StyleId| {
            let mut styled = sheet.cols.range(run.col..run.col + run.cols).filter_map(|(_, l)| l.style);
            if id == StyleId::DEFAULT { styled.next().is_none() } else { styled.filter(|s| *s == id).count() == run.cols as usize }
        };
        for (run, id) in &runs {
            let Some(id) = id.filter(|id| run.cols >= WIDE && run.col + run.cols == MAX_COLS && !from_columns(sheet, run, *id)) else { continue };
            if !self.keeps(run.rows) {
                continue;
            }
            for r in run.row..run.row + run.rows {
                sheet.rows.entry(r).or_default().style = Some(id);
            }
        }
        for (run, id) in runs {
            let row_styled = sheet.rows.get(&run.row).is_some_and(|r| r.style.is_some());
            let as_is = match id {
                Some(id) if row_styled => sheet.inherited_style_id(CellRef::new(run.row, run.col)) == id,
                Some(id) => from_columns(sheet, &run, id),
                None => !row_styled,
            };
            if as_is {
                continue;
            }
            let Some(left) = self.blanks.checked_sub(u64::from(run.rows) * u64::from(run.cols)) else {
                self.formats_left_out = true;
                continue;
            };
            self.blanks = left;
            for r in run.row..run.row + run.rows {
                for c in run.col..run.col + run.cols {
                    let at = CellRef::new(r, c);
                    let id = id.unwrap_or_else(|| sheet.cols.get(&c).and_then(|l| l.style).unwrap_or_default());
                    if sheet.cells.get(at).is_none() && sheet.inherited_style_id(at) != id {
                        sheet.set_cell(at, Cell::styled(Value::Empty, id));
                    }
                }
            }
        }
    }

    /// Notes, links, protection, and what the table's own style says.
    fn extras(&mut self, sheet: &mut Sheet, t: &layout::Table) {
        for (at, e) in &t.notes {
            sheet.comments.insert(
                *at,
                Comment {
                    uid: CommentThreadUid::default(),
                    author: e.child_text("dc:creator").map(|t| t.into_owned()).unwrap_or_default(),
                    text: paragraphs_text(e),
                    replies: vec![],
                    other_threads: vec![],
                    threaded: false,
                    resolved: false,
                    visible: e.attr("office:display") == Some("true"),
                    dates: vec![],
                    note_box: None,
                    preserved_note_text: None,
                },
            );
        }
        for (at, href) in &t.links {
            let (target, external) = match href.strip_prefix('#') {
                Some(place) => match formula::read_reference(place, &|n| self.sheet_name(n)) {
                    Some(mut r) => {
                        // `$` says nothing in a link.
                        if let RefKind::Cell(a) | RefKind::Range(a, _) = &mut r.kind {
                            (a.row_abs, a.col_abs) = (false, false);
                        }
                        if let RefKind::Range(_, b) = &mut r.kind {
                            (b.row_abs, b.col_abs) = (false, false);
                        }
                        (gridcraft_formula::printer::reference_a1(&r), false)
                    }
                    None => (place.to_string(), false),
                },
                None => (href.clone(), true),
            };
            sheet.hyperlinks.insert(*at, Hyperlink { target, tooltip: None, external, auto_pasted: false });
        }
        let own = self.styles.resolve("table", t.attr("table:style-name"));
        let own = |a: &str| own.get("style:table-properties", a);
        if own("table:display") == Some("false") {
            sheet.visibility = Visibility::Hidden;
        }
        sheet.right_to_left = own("style:writing-mode") == Some("rl-tb");
        sheet.tab_color = own("table:tab-color").or_else(|| own("tableooo:tab-color")).and_then(rgb).map(Color::Rgb);
        if t.attr("table:protected") == Some("true") {
            let allows = |name: &str, default: bool| {
                let e = t.protection.as_ref();
                e.and_then(|e| e.attr(&format!("loext:{name}")).or_else(|| e.attr(&format!("table:{name}")))).map_or(default, |v| v == "true")
            };
            sheet.protection = Some(SheetProtection {
                password: password(t.attr("table:protection-key"), t.attr("table:protection-key-digest-algorithm")),
                select_locked: allows("select-protected-cells", true),
                select_unlocked: allows("select-unprotected-cells", true),
                insert_columns: allows("insert-columns", false),
                insert_rows: allows("insert-rows", false),
                delete_columns: allows("delete-columns", false),
                delete_rows: allows("delete-rows", false),
                ..SheetProtection::default()
            });
        }
    }

    fn defined_names(&mut self, wb: &mut Workbook, names: Option<&El>, scope: Option<usize>) {
        for e in names.into_iter().flat_map(El::elements) {
            let Some(name) = e.attr("table:name") else { continue };
            let text = match e.name.as_str() {
                "table:named-range" => e.attr("table:cell-range-address").map(|r| format!("of:=[{r}]")),
                "table:named-expression" => e.attr("table:expression").map(str::to_string),
                _ => None,
            };
            let Some(expr) = text.and_then(|t| self.expression(&t)) else {
                self.unread_formula = true;
                continue;
            };
            let base = e.attr("table:base-cell-address").and_then(|b| formula::read_reference(b, &|n| self.sheet_name(n)));
            let expr = match base.map(|b| b.range().start) {
                Some(base) if base != CellRef::new(0, 0) => from_base(expr, base),
                _ => expr,
            };
            // Parentheses around a union are only how it is written.
            let expr = match expr {
                Expr::Paren(e) if matches!(*e, Expr::Binary(gridcraft_formula::BinOp::Union, ..)) => *e,
                e => e,
            };
            wb.names_mut().push(DefinedName {
                name: name.to_string(),
                scope,
                formula: gridcraft_formula::print(&expr),
                comment: String::new(),
                hidden: e.attr("loext:hidden") == Some("true"),
            });
        }
    }

    /// The ranges with filter buttons.
    fn filters(&mut self, wb: &mut Workbook, ranges: Option<&El>, lost: &mut std::collections::BTreeSet<&'static str>) {
        for e in ranges.into_iter().flat_map(|r| r.children("table:database-range")) {
            if e.child("table:filter").is_some() {
                lost.insert("filter criteria");
            }
            if e.child("table:sort").is_some() || e.elements().any(|c| c.name.starts_with("table:database-source")) {
                lost.insert("database ranges");
            }
            let shown = e.attr("table:display-filter-buttons") == Some("true");
            let range = e.attr("table:target-range-address").and_then(|r| formula::read_reference(r, &|n| self.sheet_name(n)));
            let Some((Reference { sheet: SheetSel::Named(name), .. }, range)) = range.map(|r| (r.clone(), r.range())) else { continue };
            let Some(sheet) = wb.sheet_index(&name).and_then(|i| wb.sheet_mut(i)).filter(|_| shown) else { continue };
            if sheet.autofilter.is_none() {
                sheet.autofilter = Some(AutoFilter { range, criteria: vec![] });
            } else {
                lost.insert("more than one filter on a sheet");
            }
        }
    }
}

/// The format of a value whose style states none.
fn default_format(cell: &craft_ods::Cell) -> Option<&'static str> {
    match cell.value_type? {
        craft_ods::ValueType::Date => {
            let with_time = cell.raw.as_deref().and_then(craft_ods::date_serial).is_some_and(|(_, time)| time);
            Some(if with_time { "yyyy-mm-dd hh:mm:ss.000" } else { "yyyy-mm-dd" })
        }
        craft_ods::ValueType::Time => Some("[h]:mm:ss.000"),
        craft_ods::ValueType::Percentage => Some("0.00%"),
        craft_ods::ValueType::Currency => Some("#,##0.00"),
        _ => None,
    }
}

fn map_error(e: craft_ods::Error) -> IoError {
    match e {
        craft_ods::Error::Encrypted => IoError::Format("encrypted ODS files are not supported".into()),
        craft_ods::Error::Xml(msg) => IoError::Xml(format!("ODS: {msg}")),
        craft_ods::Error::TooLarge(msg) => IoError::TooLarge(msg),
        craft_ods::Error::Invalid(msg) => IoError::Format(msg),
        other => IoError::Format(other.to_string()),
    }
}

fn map_value(v: craft_ods::Value) -> Value {
    match v {
        craft_ods::Value::Empty => Value::Empty,
        craft_ods::Value::Number(n) => Value::Number(n),
        craft_ods::Value::Text(s) => Value::Text(s),
        craft_ods::Value::Bool(b) => Value::Bool(b),
        craft_ods::Value::Error(e) => Value::Error(map_cell_error(e)),
    }
}

fn map_cell_error(e: craft_ods::CellError) -> CellError {
    match e {
        craft_ods::CellError::Null => CellError::Null,
        craft_ods::CellError::Div0 => CellError::Div0,
        craft_ods::CellError::Value => CellError::Value,
        craft_ods::CellError::Ref => CellError::Ref,
        craft_ods::CellError::Name => CellError::Name,
        craft_ods::CellError::Num => CellError::Num,
        craft_ods::CellError::NA => CellError::NA,
        craft_ods::CellError::GettingData => CellError::GettingData,
        craft_ods::CellError::Spill => CellError::Spill,
        craft_ods::CellError::Calc => CellError::Calc,
        craft_ods::CellError::Blocked => CellError::Blocked,
        _ => CellError::Value,
    }
}
