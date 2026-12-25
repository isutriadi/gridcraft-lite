//! What a `content.xml` says besides its cells' values, which `craft_ods` reads: rows and columns,
//! the styles they and the cells use, notes, links, names and filters. One pass over the events,
//! so a large sheet is never held as a tree.

use std::collections::{BTreeSet, HashMap};

use craft_xml::{Canonical, Doctype, El, Event, Node, Options};
use gridcraft_core::{CellRef, MAX_COLS, MAX_ROWS, RangeRef};

use super::{DYNAMIC, NAMESPACE};
use crate::IoError;

/// A run of alike rows or columns.
#[derive(Clone, Debug, Default)]
pub(super) struct Line {
    pub start: u32,
    pub count: u32,
    pub style: Option<String>,
    /// The style of its cells that name none.
    pub cells: Option<String>,
    pub hidden: bool,
    pub level: u8,
}

/// A run of cells that name one style.
#[derive(Clone, Copy, Debug)]
pub(super) struct Styled {
    pub row: u32,
    pub rows: u32,
    pub col: u32,
    pub cols: u32,
    /// Into [`Layout::cell_styles`].
    pub style: Option<u32>,
}

/// A formula that fills a range.
#[derive(Clone, Copy, Debug)]
pub(super) struct Matrix {
    pub range: RangeRef,
    /// It is a spilled result, not a formula entered over a range.
    pub dynamic: bool,
}

#[derive(Clone, Debug, Default)]
pub(super) struct Table {
    /// `table:table`'s attributes.
    pub attrs: Vec<(String, String)>,
    pub cols: Vec<Line>,
    pub rows: Vec<Line>,
    pub title_cols: Option<(u32, u32)>,
    pub title_rows: Option<(u32, u32)>,
    /// The line after each closed group, whose button opens it.
    pub collapsed_cols: Vec<u32>,
    pub collapsed_rows: Vec<u32>,
    pub cells: Vec<Styled>,
    pub matrices: Vec<Matrix>,
    pub notes: Vec<(CellRef, El)>,
    pub links: Vec<(CellRef, String)>,
    pub names: Option<El>,
    pub protection: Option<El>,
    /// Texts whose spaces are meant as written (see [`State::spaced`]).
    pub texts: Vec<Spaced>,
}

/// A text and the cells that have it.
#[derive(Clone, Debug)]
pub(super) struct Spaced {
    pub range: RangeRef,
    pub text: String,
}

impl Table {
    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
    }
}

#[derive(Clone, Debug, Default)]
pub(super) struct Layout {
    /// The `office:font-face-decls` and `office:automatic-styles`, under one root.
    pub styles: Option<El>,
    /// `office:spreadsheet`'s attributes.
    pub attrs: Vec<(String, String)>,
    pub tables: Vec<Table>,
    pub names: Option<El>,
    pub settings: Option<El>,
    pub filters: Option<El>,
    pub cell_styles: Vec<String>,
    /// What the file has that is not read, by name.
    pub lost: BTreeSet<&'static str>,
}

/// Elements kept whole, wherever they stand.
const KEPT: &[&str] = &[
    "office:font-face-decls",
    "office:automatic-styles",
    "table:calculation-settings",
    "table:named-expressions",
    "table:database-ranges",
    "office:annotation",
    "loext:table-protection",
    "table:table-protection",
];

/// Elements that say the file has something this reader leaves out.
const LOST: &[(&str, &str)] = &[
    ("draw:frame", "charts and pictures"),
    ("draw:object", "charts and pictures"),
    ("draw:image", "charts and pictures"),
    ("draw:custom-shape", "drawings"),
    ("draw:g", "drawings"),
    ("draw:line", "drawings"),
    ("draw:rect", "drawings"),
    ("draw:ellipse", "drawings"),
    ("draw:path", "drawings"),
    ("draw:polygon", "drawings"),
    ("draw:polyline", "drawings"),
    ("draw:connector", "drawings"),
    ("draw:control", "form controls"),
    ("form:form", "form controls"),
    ("table:content-validation", "data validation"),
    ("table:data-pilot-table", "pivot tables"),
    ("calcext:conditional-format", "conditional formatting"),
    ("calcext:sparkline-group", "sparklines"),
    ("table:tracked-changes", "tracked changes"),
    ("table:scenario", "scenarios"),
    ("table:cell-range-source", "links to other files"),
    ("table:table-source", "links to other files"),
    ("table:dde-link", "links to other files"),
    ("script:event-listener", "macros"),
];

#[derive(Default)]
struct State {
    out: Layout,
    known: HashMap<String, u32>,
    /// The open elements, by name.
    path: Vec<String>,
    /// The element being kept, its open descendants last.
    kept: Vec<El>,
    table: Option<Table>,
    /// Where the next column, row and cell go.
    next_col: u32,
    next_row: u32,
    col: u32,
    /// Whether each open group is shown.
    groups: Vec<bool>,
    title_from: u32,
    /// The text of the open cell, as written, and the cells it is for.
    text: String,
    text_of: Option<RangeRef>,
    paragraphs: u32,
    /// The text has line breaks of the XML's own, so its white space is only layout.
    wrapped: bool,
}

fn get<'a>(attrs: &'a [(String, String)], name: &str) -> Option<&'a str> {
    attrs.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
}

fn count(attrs: &[(String, String)], name: &str) -> u32 {
    get(attrs, name).and_then(|v| v.parse::<u32>().ok()).unwrap_or(1).max(1)
}

pub(super) fn read(content: &[u8]) -> Result<Layout, IoError> {
    let namespaces: Vec<(&str, &str)> = craft_odf::NAMESPACES.iter().copied().chain([("gridcraft", NAMESPACE)]).collect();
    let canonical = Canonical::new(&namespaces);
    let options = Options { doctype: Doctype::Reject, ..Options::canonical(&canonical) };
    let text = craft_xml::to_utf8(content);
    let mut events = options.events(&text);
    let mut st = State::default();
    st.out.styles = Some(El::new("office:document-content"));
    while let Some(e) = events.next().map_err(|e| IoError::Xml(format!("ODS: {e}")))? {
        match e {
            Event::Start { name, attrs } => st.start(name, attrs),
            Event::End { .. } => st.end(),
            Event::Text(t) | Event::CData(t) => {
                if let Some(e) = st.kept.last_mut() {
                    e.children.push(Node::Text(t));
                } else if st.text_of.is_some() && st.path.iter().any(|p| p == "text:p") {
                    st.wrapped |= t.contains(['\n', '\r', '\t']);
                    st.text.push_str(&t);
                }
            }
            Event::Pi { .. } | Event::Comment(_) => {}
        }
    }
    Ok(st.out)
}

impl State {
    fn start(&mut self, name: String, attrs: Vec<(String, String)>) {
        if !self.kept.is_empty() || KEPT.contains(&name.as_str()) {
            let mut e = El::new(name.as_str());
            e.attrs = attrs;
            self.kept.push(e);
            self.path.push(name);
            return;
        }
        if let Some((_, what)) = LOST.iter().find(|(n, _)| *n == name) {
            self.out.lost.insert(what);
        }
        let in_table = self.path.last().map(String::as_str) == Some("office:spreadsheet");
        match name.as_str() {
            "office:spreadsheet" => self.out.attrs = attrs,
            "table:table" if in_table => {
                self.table = Some(Table { attrs, ..Table::default() });
                (self.next_col, self.next_row) = (0, 0);
                self.groups.clear();
            }
            "table:table-column-group" | "table:table-row-group" => self.groups.push(get(&attrs, "table:display") != Some("false")),
            "table:table-header-columns" => self.title_from = self.next_col,
            "table:table-header-rows" => self.title_from = self.next_row,
            "table:table-column" => {
                let line = self.line(&attrs, self.next_col, "table:number-columns-repeated", MAX_COLS);
                self.next_col += line.count;
                if let Some(t) = self.table.as_mut().filter(|_| line.count > 0) {
                    t.cols.push(line);
                }
            }
            "table:table-row" => {
                let line = self.line(&attrs, self.next_row, "table:number-rows-repeated", MAX_ROWS);
                self.next_row += line.count;
                self.col = 0;
                if let Some(t) = self.table.as_mut() {
                    t.rows.push(line);
                }
            }
            "table:table-cell" | "table:covered-table-cell" => self.cell(&attrs),
            "text:p" => {
                if self.paragraphs > 0 {
                    self.text.push('\n');
                }
                self.paragraphs += 1;
            }
            "text:s" => self.text.extend(std::iter::repeat_n(' ', count(&attrs, "text:c").min(1000) as usize)),
            "text:tab" => self.text.push('\t'),
            "text:line-break" => self.text.push('\n'),
            "text:a" => {
                if let (Some(at), Some(href)) = (self.place(), get(&attrs, "xlink:href"))
                    && let Some(t) = self.table.as_mut()
                    && t.links.last().is_none_or(|(last, _)| *last != at)
                {
                    t.links.push((at, href.to_string()));
                }
            }
            "text:span" if self.place().is_some() && get(&attrs, "text:style-name").is_some() => {
                self.out.lost.insert("text with several formats in one cell");
            }
            "table:filter" => {
                self.out.lost.insert("filter criteria");
            }
            _ => {}
        }
        self.path.push(name);
    }

    fn line(&self, attrs: &[(String, String)], start: u32, repeated: &str, limit: u32) -> Line {
        let own = |a: &str| get(attrs, a).map(str::to_string);
        Line {
            start,
            count: count(attrs, repeated).min(limit.saturating_sub(start)),
            style: own("table:style-name"),
            cells: own("table:default-cell-style-name"),
            hidden: matches!(get(attrs, "table:visibility"), Some("collapse" | "filter")) || self.groups.contains(&false),
            level: u8::try_from(self.groups.len()).unwrap_or(u8::MAX).min(7),
        }
    }

    fn cell(&mut self, attrs: &[(String, String)]) {
        let col = self.col;
        let cols = count(attrs, "table:number-columns-repeated").min(MAX_COLS.saturating_sub(col));
        self.col += cols;
        let Some(table) = self.table.as_mut() else { return };
        let Some((row, rows)) = table.rows.last().map(|r| (r.start, r.count)).filter(|(_, n)| *n > 0 && cols > 0) else { return };
        let style = get(attrs, "table:style-name").map(|name| match self.known.get(name) {
            Some(i) => *i,
            None => {
                let i = u32::try_from(self.out.cell_styles.len()).unwrap_or(u32::MAX);
                self.out.cell_styles.push(name.to_string());
                self.known.insert(name.to_string(), i);
                i
            }
        });
        self.text.clear();
        (self.paragraphs, self.wrapped) = (0, false);
        let is_text = get(attrs, "office:value-type") == Some("string") && get(attrs, "office:string-value").is_none();
        self.text_of = is_text.then(|| RangeRef::new(CellRef::new(row, col), CellRef::new(row + rows - 1, col + cols - 1)));
        match table.cells.last_mut() {
            Some(last) if last.row == row && last.style == style && last.col + last.cols == col => last.cols += cols,
            _ => table.cells.push(Styled { row, rows, col, cols, style }),
        }
        if get(attrs, "table:number-matrix-columns-spanned").is_some() || get(attrs, "table:number-matrix-rows-spanned").is_some() {
            let last = CellRef::new(
                (row + (count(attrs, "table:number-matrix-rows-spanned") - 1).min(MAX_ROWS)).min(MAX_ROWS - 1),
                (col + (count(attrs, "table:number-matrix-columns-spanned") - 1).min(MAX_COLS)).min(MAX_COLS - 1),
            );
            table.matrices.push(Matrix { range: RangeRef::new(CellRef::new(row, col), last), dynamic: get(attrs, DYNAMIC) == Some("true") });
        }
        if get(attrs, "table:content-validation-name").is_some() {
            self.out.lost.insert("data validation");
        }
    }

    /// The cell being read.
    fn place(&self) -> Option<CellRef> {
        let row = self.table.as_ref()?.rows.last()?.start;
        Some(CellRef::new(row, self.col.checked_sub(1)?))
    }

    fn end(&mut self) {
        let Some(name) = self.path.pop() else { return };
        if let Some(e) = self.kept.pop() {
            match self.kept.last_mut() {
                Some(parent) => parent.children.push(Node::El(e)),
                None => self.keep(e),
            }
            return;
        }
        let title = (self.title_from, self.next_col.max(1) - 1, self.next_row.max(1) - 1);
        match name.as_str() {
            "table:table-cell" | "table:covered-table-cell" => self.spaced(),
            "table:table" if self.path.last().map(String::as_str) == Some("office:spreadsheet") => self.out.tables.extend(self.table.take()),
            "table:table-column-group" | "table:table-row-group" => {
                let shown = self.groups.pop().unwrap_or(true);
                if let Some(t) = self.table.as_mut().filter(|_| !shown) {
                    if name == "table:table-row-group" { t.collapsed_rows.push(self.next_row) } else { t.collapsed_cols.push(self.next_col) }
                }
            }
            "table:table-header-columns" => {
                if let Some(t) = self.table.as_mut() {
                    t.title_cols = Some((t.title_cols.map_or(title.0, |(a, _)| a), title.1));
                }
            }
            "table:table-header-rows" => {
                if let Some(t) = self.table.as_mut() {
                    t.title_rows = Some((t.title_rows.map_or(title.0, |(a, _)| a), title.2));
                }
            }
            _ => {}
        }
    }

    /// ODF folds a run of spaces into one, and drops those a paragraph starts with. LibreOffice
    /// Calc writes such spaces as they are all the same, and reads them back: in a text without
    /// line breaks of the XML's own they are part of it.
    fn spaced(&mut self) {
        let Some(range) = self.text_of.take().filter(|_| !self.wrapped) else { return };
        let kept = self.text.contains("  ") || self.text.split('\n').any(|l| l.starts_with(' ') || l.ends_with(' '));
        if let Some(t) = self.table.as_mut().filter(|_| kept) {
            t.texts.push(Spaced { range, text: std::mem::take(&mut self.text) });
        }
    }

    fn keep(&mut self, e: El) {
        match e.name.as_str() {
            "office:font-face-decls" | "office:automatic-styles" => {
                if let Some(root) = self.out.styles.as_mut() {
                    root.children.push(Node::El(e));
                }
            }
            "table:calculation-settings" => self.out.settings = Some(e),
            "table:database-ranges" => self.out.filters = Some(e),
            "table:named-expressions" => match self.table.as_mut() {
                Some(t) => t.names = Some(e),
                None => self.out.names = Some(e),
            },
            "office:annotation" => {
                if let (Some(at), Some(t)) = (self.place(), self.table.as_mut()) {
                    t.notes.push((at, e));
                }
            }
            _ => {
                if let Some(t) = self.table.as_mut() {
                    t.protection = Some(e);
                }
            }
        }
    }
}
