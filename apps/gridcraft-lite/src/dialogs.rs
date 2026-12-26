//! What each dialog asks, and the engine commands its answers become.
use gridcraft_core::{CellRef, RangeRef, col_to_letters};
use gridcraft_engine::{Session, display, regional, selection};
use gridcraft_model::{BorderStyle, Color, Fill, HAlign, ObjRef, Orientation, PatternType, Sheet, Style, Underline, VAlign, Workbook};
use serde_json::{Value as Json, json};

use crate::colors;
use crate::edit::{canonical, local};
use crate::form::{Field, Form, number};
use crate::lang::{fill, tr};

pub(crate) const DOCUMENTS: [&str; 10] = ["xlsx", "xlsm", "xls", "xlsb", "ods", "csv", "tsv", "txt", "html", "htm"];
/// What a workbook is saved as: today's formats. The old .xls is only opened.
pub(crate) const SAVES: [&str; 5] = ["xlsx", "ods", "csv", "tsv", "html"];
/// Files that Import Text takes.
pub(crate) const TEXTS: [&str; 3] = ["csv", "tsv", "txt"];
pub(crate) const PICTURES: [&str; 3] = ["png", "jpg", "jpeg"];
pub(crate) const FONTS: [&str; 6] = ["Arial", "Calibri", "Courier New", "DejaVu Sans", "Tahoma", "Times New Roman"];
pub(crate) const SIZES: [&str; 14] = ["8", "9", "10", "11", "12", "14", "16", "18", "20", "22", "24", "28", "36", "48"];
type Table = [(&'static str, &'static str)];
pub(crate) const BORDERS: [(&str, &str); 12] = [
    ("None", "none"),
    ("All", "all"),
    ("Outline", "outside"),
    ("Thick Outline", "thickOutside"),
    ("Inside", "inside"),
    ("Top", "top"),
    ("Bottom", "bottom"),
    ("Left", "left"),
    ("Right", "right"),
    ("Double Bottom", "doubleBottom"),
    ("Top and Bottom", "topBottom"),
    ("Top and Double Bottom", "topDoubleBottom"),
];
const LINES: [(&str, &str); 7] =
    [("Thin", "thin"), ("Medium", "medium"), ("Thick", "thick"), ("Dashed", "dashed"), ("Dotted", "dotted"), ("Double", "double"), ("Hair", "hair")];
const HORIZONTAL: [(&str, &str); 7] = [
    ("General", "General"),
    ("Left", "Left"),
    ("Center", "Center"),
    ("Right", "Right"),
    ("Fill", "Fill"),
    ("Justify", "Justify"),
    ("Center Across Selection", "CenterAcross"),
];
const VERTICAL: [(&str, &str); 4] = [("Top", "Top"), ("Center", "Center"), ("Bottom", "Bottom"), ("Justify", "Justify")];
const CATEGORIES: [&str; 11] =
    ["General", "Number", "Currency", "Accounting", "Date", "Time", "Percentage", "Fraction", "Scientific", "Text", "Custom"];
const DATES: [&str; 8] = ["dd/mm/yyyy", "d mmm yyyy", "d mmmm yyyy", "dddd, d mmmm yyyy", "mmm yyyy", "yyyy-mm-dd", "m/d/yyyy", "dd/mm/yyyy hh:mm"];
const CHARTS: [(&str, &str); 8] = [
    ("Column", "column"),
    ("Bar", "bar"),
    ("Line", "line"),
    ("Pie", "pie"),
    ("XY (Scatter)", "scatter"),
    ("Area", "area"),
    ("Doughnut", "doughnut"),
    ("Radar", "radar"),
];
const SUBTYPES: [(&str, &str); 4] = [("Clustered", "clustered"), ("Stacked", "stacked"), ("100% Stacked", "stacked100"), ("With Markers", "markers")];
const LEGENDS: [(&str, &str); 5] = [("Right", "right"), ("Bottom", "bottom"), ("Top", "top"), ("Left", "left"), ("None", "none")];
const SHAPES: [(&str, &str); 7] = [
    ("Rectangle", "rectangle"),
    ("Rounded Rectangle", "roundedRectangle"),
    ("Ellipse", "ellipse"),
    ("Triangle", "triangle"),
    ("Line", "line"),
    ("Arrow", "arrow"),
    ("Text Box", "textBox"),
];
const PASTES: [(&str, &str); 8] = [
    ("All", "all"),
    ("Formulas", "formulas"),
    ("Values", "values"),
    ("Formats", "formats"),
    ("Comments", "comments"),
    ("Validation", "validation"),
    ("All Except Borders", "allExceptBorders"),
    ("Column Widths", "columnWidths"),
];
const OPERATIONS: [(&str, &str); 5] = [("None", "none"), ("Add", "add"), ("Subtract", "subtract"), ("Multiply", "multiply"), ("Divide", "divide")];
const COMPARISONS: [(&str, &str); 8] = [
    ("between", "between"),
    ("not between", "notBetween"),
    ("equal to", "equal"),
    ("not equal to", "notEqual"),
    ("greater than", "greater"),
    ("less than", "less"),
    ("greater than or equal to", "greaterOrEqual"),
    ("less than or equal to", "lessOrEqual"),
];
const ALLOWED: [(&str, &str); 8] = [
    ("Any Value", "any"),
    ("Whole Number", "whole"),
    ("Decimal", "decimal"),
    ("List", "list"),
    ("Date", "date"),
    ("Time", "time"),
    ("Text Length", "textLength"),
    ("Custom", "custom"),
];
const RULES: [(&str, &str); 7] = [
    ("Cell Value Is", "cellIs"),
    ("Formula Is", "expression"),
    ("Contains Text", "containsText"),
    ("Duplicate Values", "duplicate"),
    ("Top 10", "top10"),
    ("Above Average", "aboveAverage"),
    ("Data Bars", "dataBar"),
];
const LOOKS: [(&str, &str); 5] = [
    ("Light Red with Dark Red Text", "lightRedFillDarkRedText"),
    ("Yellow Fill", "yellowFill"),
    ("Green Fill", "greenFill"),
    ("Red Text", "redText"),
    ("Red Border", "redBorder"),
];
/// Functions of subtotals and pivot tables.
const FUNCTIONS: [(&str, &str); 5] = [("Sum", "sum"), ("Count", "count"), ("Average", "average"), ("Max", "max"), ("Min", "min")];
const CELL_STYLES: [&str; 11] = ["Normal", "Good", "Bad", "Neutral", "Title", "Heading 1", "Heading 2", "Heading 3", "Heading 4", "Total", "Input"];
const PAPERS: [&str; 6] = ["A4", "F4", "Letter", "Legal", "A5", "A3"];
const CHARACTERS: &str = "©®™§¶†‡•…–—‘’“”«»°±×÷≈≠≤≥∞√∑∫∂∆πµΩαβγδθλσφω←↑→↓↔½¼¾¹²³€£¥¢ƒ♠♣♥♦■□▲▼●○";
pub(crate) const KINDS: [&str; 10] =
    ["All", "Financial", "Date & Time", "Math & Trig", "Statistical", "Lookup & Reference", "Database", "Text", "Logical", "Information"];
const NO_COLUMN: &str = "-";
mod analysis;
mod review;
pub(crate) use analysis::{filter_picked, pivot_here, pivot_picked, scenario_picked, solve, toggle_item};
pub(crate) use review::references;

const OK: [&str; 2] = ["OK", "Cancel"];

/// Engine commands to run as one undo step.
pub(crate) type Steps = Vec<(&'static str, Json)>;
type Answer = Result<Steps, String>;

fn names(table: &Table) -> Vec<String> {
    table.iter().map(|t| t.0.to_owned()).collect()
}

/// The table's value for a shown name.
pub(crate) fn value_of(table: &Table, name: &str) -> Option<&'static str> {
    table.iter().find(|t| t.0 == name).map(|t| t.1)
}

fn name_of(table: &Table, value: &str) -> &'static str {
    table.iter().find(|t| t.1.eq_ignore_ascii_case(value)).map_or("", |t| t.0)
}

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

/// A colour of the workbook as a dialog's field has it.
pub(crate) fn color_text(wb: &Workbook, c: Color, none: &'static str) -> String {
    let Some([r, g, b]) = c.resolve(&wb.theme).filter(|_| c != Color::Auto) else { return none.to_owned() };
    colors::text(u32::from_be_bytes([0, r, g, b]))
}

/// The fill of a cell, for its field and for the toolbar.
pub(crate) fn fill_text(wb: &Workbook, fill: &Fill) -> String {
    if fill.pattern == PatternType::None { "No Fill".to_owned() } else { color_text(wb, fill.fg, "Automatic") }
}

fn pick(id: &'static str, label: &'static str, table: &Table, now: &str) -> Field {
    Field::choice(id, label, names(table), now)
}

/// The workbook, sheet and active cell a dialog is about.
struct Place<'a> {
    wb: &'a Workbook,
    si: usize,
    sh: &'a Sheet,
    at: CellRef,
    range: RangeRef,
}

fn place(s: &Session) -> Option<Place<'_>> {
    let d = s.active()?;
    let si = d.sheet_index();
    Some(Place { wb: &d.wb, si, sh: d.wb.sheet(si)?, at: d.selection.active, range: d.selection.current() })
}

impl Place<'_> {
    fn style(&self) -> &Style {
        self.wb.styles.get(self.sh.style_id(self.at))
    }

    /// The selection, or the filled cells around a single one.
    fn data(&self) -> RangeRef {
        let used = |r: RangeRef| self.sh.used_range().and_then(|u| r.intersection(&u)).unwrap_or(r);
        if self.range.is_single() { selection::current_region(self.sh, self.at) } else { used(self.range) }
    }

    /// Columns of the data as `B: Header`.
    fn columns(&self) -> Vec<String> {
        let r = self.data();
        let head = |c: u32| display::cell_text(self.wb, self.sh, CellRef::new(r.start.row, c));
        (r.start.col..=r.end.col.min(r.start.col + 99)).map(|c| format!("{}: {}", col_to_letters(c), head(c))).collect()
    }

    fn sheets(&self, hidden: bool) -> Vec<String> {
        let shown = |s: &&std::sync::Arc<Sheet>| (s.visibility == gridcraft_model::Visibility::Visible) != hidden;
        self.wb.sheets.iter().filter(shown).map(|s| s.name.clone()).collect()
    }
}

/// `B` of `B: Header`.
fn column(text: &str) -> Option<&str> {
    text.split_once(':').map(|(c, _)| c)
}

/// The dialog called `name`. Files, messages and unsaved work have their own.
pub(crate) fn build(s: &mut Session, name: &str) -> Option<Form> {
    if name == "spelling" {
        return spelling(s);
    }
    let p = place(s)?;
    cell_form(&p, name).or_else(|| data_form(&p, name)).or_else(|| sheet_form(&p, name)).or_else(|| other_form(s, name))
}

fn cell_form(p: &Place, name: &str) -> Option<Form> {
    Some(match name {
        "formatCells" => format_cells(p),
        "pasteSpecial" => {
            let fields = vec![
                pick("what", "Paste", &PASTES, "All"),
                pick("operation", "Operation", &OPERATIONS, "None"),
                Field::check("blanks", "Skip blanks", false),
                Field::check("transpose", "Transpose", false),
            ];
            Form::new("pasteSpecial", "Paste Special", fields, &OK)
        }
        "series" => {
            let fields = vec![
                Field::choice(
                    "direction",
                    "Series in",
                    strings(&["Columns", "Rows"]),
                    if p.range.end.row > p.range.start.row { "Columns" } else { "Rows" },
                ),
                Field::choice("type", "Type", strings(&["Linear", "Growth", "Date", "AutoFill"]), "Linear"),
                Field::choice("unit", "Date unit", strings(&["Day", "Weekday", "Month", "Year"]), "Day"),
                Field::text("step", "Step value", "1"),
                Field::text("stop", "Stop value", ""),
            ];
            Form::new("series", "Series", fields, &OK)
        }
        "insertCells" | "deleteCells" => {
            let insert = name == "insertCells";
            let ways = if insert { &INSERTS } else { &DELETES };
            let form = if insert { "insertCells" } else { "deleteCells" };
            Form::new(form, if insert { "Insert" } else { "Delete" }, vec![pick("shift", "Cells", ways, ways[1].0)], &OK)
        }
        "find" | "replace" => {
            let mut fields = vec![Field::text("text", "Find what", "")];
            if name == "replace" {
                fields.push(Field::text("with", "Replace with", ""));
            }
            fields.push(Field::choice("within", "Within", strings(&["Sheet", "Workbook"]), "Sheet"));
            fields.push(Field::check("case", "Match case", false));
            fields.push(Field::check("whole", "Entire cells only", false));
            if name == "find" {
                Form::new("find", "Find", fields, &["Find Next", "Close"])
            } else {
                Form::new("replace", "Replace", fields, &["Find Next", "Replace", "Replace All", "Close"])
            }
        }
        "goto" => {
            let known = p.wb.names.iter().filter(|n| !n.hidden).map(|n| n.name.clone()).collect();
            Form::new("goto", "Go To", vec![Field::text("reference", "Reference", ""), Field::list("list", known, None, 6)], &OK)
        }
        "comment" => {
            let text = p.sh.comments.get(&p.at).map(|c| c.text.replace('\n', " ")).unwrap_or_default();
            Form::new("comment", "Comment", vec![Field::note(p.at.a1()), Field::text("text", "Text", text)], &["OK", "Delete", "Cancel"])
        }
        "link" => {
            let target = p.sh.hyperlinks.get(&p.at).map(|l| l.target.clone()).unwrap_or_default();
            let fields = vec![Field::note(tr("A web address, a file, or a place such as Sheet2!A1")), Field::text("target", "Address", target)];
            Form::new("link", "Hyperlink", fields, &["OK", "Remove", "Cancel"])
        }
        "symbol" => Form::new("symbol", "Symbol", vec![Field::palette("char", CHARACTERS)], &["Insert", "Close"]),
        "conditional" => {
            let fields = vec![
                pick("type", "Condition", &RULES, "Cell Value Is"),
                pick("operator", "Comparison", &COMPARISONS, "greater than"),
                Field::text("value", "Value", ""),
                Field::text("value2", "And", ""),
                pick("look", "Format", &LOOKS, LOOKS[0].0),
                Field::note(tr("Clear Rules removes the conditions of the selected cells.")),
            ];
            Form::new("conditional", "Conditional Formatting", fields, &["OK", "Clear Rules", "Cancel"])
        }
        "style" => Form::new("style", "Style", vec![Field::choice("style", "Style name", strings(&CELL_STYLES), "Normal")], &OK),
        _ => return None,
    })
}

const INSERTS: [(&str, &str); 4] = [("Shift cells right", "right"), ("Shift cells down", "down"), ("Entire row", "row"), ("Entire column", "column")];
const DELETES: [(&str, &str); 4] = [("Shift cells left", "left"), ("Shift cells up", "up"), ("Entire row", "row"), ("Entire column", "column")];

fn data_form(p: &Place, name: &str) -> Option<Form> {
    let columns = |none: bool| if none { vec![NO_COLUMN.to_owned()] } else { vec![] }.into_iter().chain(p.columns()).collect::<Vec<_>>();
    let here = || columns(false).into_iter().find(|c| column(c) == Some(&col_to_letters(p.at.col))).unwrap_or_default();
    let orders = || strings(&["Ascending", "Descending"]);
    Some(match name {
        "sort" => {
            let fields = vec![
                Field::choice("column", "Sort by", columns(false), &here()),
                Field::choice("order", "", orders(), "Ascending"),
                Field::choice("column2", "Then by", columns(true), NO_COLUMN),
                Field::choice("order2", "", orders(), "Ascending"),
                Field::choice("column3", "Then by", columns(true), NO_COLUMN),
                Field::choice("order3", "", orders(), "Ascending"),
                Field::check("header", "The first row is a header", true),
            ];
            Form::new("sort", "Sort", fields, &OK)
        }
        "subtotal" => {
            let last = columns(false).pop().unwrap_or_default();
            let fields = vec![
                Field::choice("column", "At each change in", columns(false), &here()),
                pick("function", "Use function", &FUNCTIONS, "Sum"),
                Field::choice("column2", "Add subtotal to", columns(false), &last),
            ];
            Form::new("subtotal", "Subtotal", fields, &OK)
        }
        "pivot" => {
            let mut heads: Vec<String> = columns(true);
            let row = heads.get(1).cloned().unwrap_or_default();
            let last = heads.last().cloned().unwrap_or_default();
            heads.truncate(100);
            let fields = vec![
                Field::note(fill(tr("Data: {0}"), &[&p.data().a1()])),
                Field::choice("column", "Row field", heads.clone(), &row),
                Field::choice("column2", "Column field", heads.clone(), NO_COLUMN),
                Field::choice("column3", "Data field", heads, &last),
                pick("function", "Summarize by", &FUNCTIONS, "Sum"),
            ];
            Form::new("pivot", "PivotTable", fields, &OK)
        }
        "validation" => {
            let fields = vec![
                pick("type", "Allow", &ALLOWED, "List"),
                pick("operator", "Data", &COMPARISONS, "between"),
                Field::text("formula1", "Source or minimum", ""),
                Field::text("formula2", "Maximum", ""),
                Field::text("message", "Error message", ""),
                Field::note(tr("A list is a range such as =$A$1:$A$5, or items between commas.")),
            ];
            Form::new("validation", "Data Validation", fields, &["OK", "Clear All", "Cancel"])
        }
        "textToColumns" => {
            let fields = vec![
                Field::check("tab", "Tab", true),
                Field::check("semicolon", "Semicolon", true),
                Field::check("comma", "Comma", false),
                Field::check("space", "Space", false),
                Field::text("other", "Other", ""),
                Field::check("runs", "Treat runs of delimiters as one", false),
            ];
            Form::new("textToColumns", "Text to Columns", fields, &OK)
        }
        "goalSeek" => {
            let fields =
                vec![Field::text("set", "Set cell", p.at.a1()), Field::text("to", "To value", ""), Field::text("changing", "By changing cell", "")];
            Form::new("goalSeek", "Goal Seek", fields, &OK)
        }
        "chart" => {
            let fields = vec![
                pick("type", "Chart type", &CHARTS, "Column"),
                pick("subtype", "Sub-type", &SUBTYPES, "Clustered"),
                Field::text("range", "Data range", p.data().a1()),
                Field::text("title", "Chart title", ""),
                pick("legend", "Legend", &LEGENDS, "Right"),
                Field::check("labels", "Show values", false),
                pick("trendline", "Trendline", &CHART_TRENDS, "None"),
                Field::check("equation", "Show equation", true),
            ];
            Form::new("chart", "Chart", fields, &OK)
        }
        _ => return None,
    })
}

fn sheet_form(p: &Place, name: &str) -> Option<Form> {
    Some(match name {
        "rowHeight" => {
            let points = f64::from(p.sh.row_height(p.at.row)) * 0.75;
            Form::new("rowHeight", "Row Height", vec![Field::number("size", "Row height", points)], &OK)
        }
        "columnWidth" => {
            let chars = gridcraft_model::points_to_chars(f64::from(p.sh.col_width(p.at.col)));
            Form::new("columnWidth", "Column Width", vec![Field::number("size", "Column width", chars)], &OK)
        }
        "renameSheet" => Form::new("renameSheet", "Rename Sheet", vec![Field::text("name", "Sheet name", p.sh.name.clone())], &OK),
        "moveSheet" => {
            let mut list = p.sheets(false);
            list.push(tr("(move to end)").to_owned());
            let fields = vec![Field::note(tr("Before sheet:")), Field::list("sheet", list, Some(0), 7), Field::check("copy", "Create a copy", false)];
            Form::new("moveSheet", "Move or Copy", fields, &OK)
        }
        "unhideSheet" => Form::new("unhideSheet", "Unhide Sheet", vec![Field::list("sheet", p.sheets(true), Some(0), 7)], &OK),
        "deleteSheet" => {
            let ask = fill(tr("Delete {0} and everything on it?"), &[&p.sh.name]);
            Form::new("deleteSheet", "Delete Sheet", vec![Field::note(ask)], &OK)
        }
        "protect" => {
            let fields = vec![Field::note(tr("Locked cells can no longer be changed.")), Field::text("password", "Password (optional)", "")];
            Form::new("protect", "Protect Sheet", fields, &OK)
        }
        "unprotect" => Form::new("unprotect", "Unprotect Sheet", vec![Field::text("password", "Password", "")], &OK),
        "zoom" => {
            let items = strings(&["200", "150", "125", "100", "75", "50", "25"]);
            Form::new("zoom", "Zoom", vec![Field::number("percent", "Percent", f64::from(p.sh.zoom)), Field::list("list", items, None, 7)], &OK)
        }
        "pageSetup" => page_setup(p),
        "print" => {
            let fields = vec![
                Field::choice("sheets", "Print", strings(&["Active Sheet", "Entire Workbook", "Selection"]), "Active Sheet"),
                Field::text("from", "From page", ""),
                Field::text("to", "To page", ""),
                Field::text("copies", "Copies", "1"),
            ];
            Form::new("print", "Print", fields, &["Print", "Cancel"])
        }
        "properties" => {
            let v = &p.wb.props;
            let fields = vec![
                Field::text("title", "Title", v.title.clone()),
                Field::text("subject", "Subject", v.subject.clone()),
                Field::text("author", "Author", v.author.clone()),
                Field::text("company", "Company", v.company.clone()),
                Field::text("keywords", "Keywords", v.keywords.clone()),
                Field::text("description", "Comments", v.description.clone()),
            ];
            Form::new("properties", "Properties", fields, &OK)
        }
        "shape" => {
            let fields = vec![
                pick("kind", "Shape", &SHAPES, "Rectangle"),
                Field::text("text", "Text", ""),
                Field::color("fill", "Fill color", "No Fill", "#FFFFFF"),
            ];
            Form::new("shape", "Shape", fields, &OK)
        }
        "name" => {
            let known = p.wb.names.iter().filter(|n| !n.hidden).map(|n| n.name.clone()).collect();
            let refers = format!("={}!{}", gridcraft_core::quote_sheet(&p.sh.name), absolute(p.range));
            let fields = vec![Field::text("name", "Name", ""), Field::text("refers", "Refers to", refers), Field::list("list", known, None, 6)];
            Form::new("name", "Define Name", fields, &["Add", "Delete", "Close"])
        }
        _ => return None,
    })
}

fn other_form(s: &mut Session, name: &str) -> Option<Form> {
    let note = |text: &str| Field::note(tr(text));
    Some(match name {
        "function" => {
            let fields = vec![
                Field::choice("kind", "Category", strings(&KINDS), "All"),
                Field::list("function", functions(s, "All"), Some(0), 9),
                Field::note(""),
                Field::note(""),
            ];
            let mut form = Form::new("function", "Insert Function", fields, &OK);
            describe(s, &mut form);
            form
        }
        "pivotFields" | "pivotItems" | "pivotOptions" | "advancedFilter" | "consolidate" | "dataTable" | "scenarios" | "solver" => {
            return analysis::form(s, name);
        }
        "keys" => {
            let lines = [
                "F2  edit the cell      Ctrl+1  format cells      F4  $ in a reference",
                "Enter, Tab  next cell      Esc  cancel      Alt+Enter  new line",
                "Ctrl+arrow  end of the data      Shift  extend the selection",
                "Ctrl+Page Up, Ctrl+Page Down  other sheets      F5  go to",
                "Alt+=  sum      Shift+F3  insert function      F11  chart",
                "Alt+letter or F10  menus      F6  toolbar      Shift+F10  context menu",
                "Alt+Down  list of a filter, a validation or the column",
                "Tab  next field in a dialog      Ctrl+Tab  next tab",
            ];
            Form::new("message", "Keyboard Shortcuts", lines.iter().map(|l| note(l)).collect(), &["OK"])
        }
        "about" => {
            let fields = vec![
                Field::note(format!("Ruztpi GridCraft {}", env!("CARGO_PKG_VERSION"))),
                note("The GridCraft engine in a light window for the Raspberry Pi."),
                note("MIT or Apache-2.0"),
            ];
            Form::new("message", "About Ruztpi GridCraft", fields, &["OK"])
        }
        _ => return None,
    })
}

/// `$A$1:$B$9` for a range.
fn absolute(r: RangeRef) -> String {
    let one = |c: CellRef| format!("${}${}", col_to_letters(c.col), c.row + 1);
    if r.is_single() { one(r.start) } else { format!("{}:{}", one(r.start), one(r.end)) }
}

// ---- Functions ----

/// Names of a category's functions.
pub(crate) fn functions(s: &mut Session, kind: &str) -> Vec<String> {
    let params = if kind == "All" { json!({}) } else { json!({"category": kind}) };
    let list = s.execute("formulas.functions", params).unwrap_or_default();
    let mut names: Vec<String> = list.as_array().into_iter().flatten().filter_map(|f| f["name"].as_str().map(str::to_owned)).collect();
    names.sort_unstable();
    names
}

/// A function's arguments and what it does.
pub(crate) fn describe_function(s: &mut Session, name: &str) -> Option<(String, String)> {
    let list = s.execute("formulas.functions", json!({"search": name})).ok()?;
    let f = list.as_array()?.iter().find(|f| f["name"] == name)?;
    let separator = s.active().map_or(',', |d| crate::edit::syntax(&d.wb).list_separator());
    let signature = f["signature"].as_str()?.replace(',', &separator.to_string());
    Some((signature, f["description"].as_str().unwrap_or_default().to_owned()))
}

/// Show what the chosen function does under the list.
pub(crate) fn describe(s: &mut Session, form: &mut Form) {
    let (signature, about) = describe_function(s, &form.get("function")).unwrap_or_default();
    let n = form.fields.len();
    if let Some([first, second]) = form.fields.get_mut(n - 2..) {
        first.text = signature;
        second.text = about;
    }
}

// ---- Format Cells ----

const TABS: [&str; 6] = ["Number", "Alignment", "Font", "Border", "Patterns", "Protection"];

fn format_cells(p: &Place) -> Form {
    let st = p.style();
    let code = st.num_fmt.as_str();
    let h = match st.align.h {
        HAlign::Distributed => HAlign::Justify,
        h => h,
    };
    let v = match st.align.v {
        VAlign::Distributed => VAlign::Justify,
        v => v,
    };
    let merged = p.sh.merge_at(p.at).is_some();
    let fields = vec![
        Field::choice("category", "Category", strings(&CATEGORIES), if code == "General" { "General" } else { "Custom" }),
        Field::text("decimals", "Decimal places", "2"),
        Field::check("separator", "Use 1000 separator", true),
        Field::choice("date", "Date type", strings(&DATES), DATES[0]),
        Field::text("code", "Custom code", code),
        pick("h", "Horizontal", &HORIZONTAL, name_of(&HORIZONTAL, &format!("{h:?}"))).tab(1),
        pick("v", "Vertical", &VERTICAL, name_of(&VERTICAL, &format!("{v:?}"))).tab(1),
        Field::text("indent", "Indent", st.align.indent.to_string()).tab(1),
        Field::text("rotation", "Degrees", st.align.rotation.to_string()).tab(1),
        Field::check("wrap", "Wrap text", st.align.wrap).tab(1),
        Field::check("shrink", "Shrink to fit", st.align.shrink).tab(1),
        Field::check("merge", "Merge cells", merged).tab(1),
        Field::choice("font", "Font", fonts(&st.font.name), &st.font.name).tab(2),
        Field::text("size", "Size", number(f64::from(st.font.size))).tab(2),
        Field::color("color", "Color", "Automatic", &color_text(p.wb, st.font.color, "Automatic")).tab(2),
        Field::check("bold", "Bold", st.font.bold).tab(2),
        Field::check("italic", "Italic", st.font.italic).tab(2),
        Field::check("underline", "Underline", st.font.underline != Underline::None).tab(2),
        Field::check("strike", "Strikethrough", st.font.strike).tab(2),
        pick("border", "Border", &BORDERS, "").tab(3),
        pick("style", "Line style", &LINES, if st.borders.bottom.style == BorderStyle::Double { "Double" } else { "Thin" }).tab(3),
        Field::color("lines", "Color", "Automatic", "Automatic").tab(3),
        Field::color("fill", "Cell color", "No Fill", &fill_text(p.wb, &st.fill)).tab(4),
        Field::check("locked", "Locked", st.protection.locked).tab(5),
        Field::check("hidden", "Hidden", st.protection.hidden).tab(5),
        Field::note(tr("These work once the sheet is protected.")).tab(5),
    ];
    Form::new("formatCells", "Format Cells", fields, &OK).tabbed(&TABS)
}

/// Fonts to choose from, with the one in use.
pub(crate) fn fonts(now: &str) -> Vec<String> {
    let mut all = strings(&FONTS);
    if !now.is_empty() && !FONTS.contains(&now) {
        all.push(now.to_owned());
    }
    all.sort_unstable();
    all
}

fn count(f: &Form, id: &str, range: std::ops::RangeInclusive<i32>) -> Result<i32, String> {
    let v = f.num(id)?;
    if v.fract() == 0.0 && range.contains(&(v as i32)) {
        Ok(v as i32)
    } else {
        Err(fill(tr("Enter {0} to {1}"), &[&range.start().to_string(), &range.end().to_string()]))
    }
}

/// The number format the Number tab describes.
fn number_code(f: &Form, wb: &Workbook) -> Result<String, String> {
    let digits = count(f, "decimals", 0..=30)? as usize;
    let tail = if digits == 0 { String::new() } else { format!(".{}", "0".repeat(digits)) };
    let plain = if f.on("separator") { format!("#,##0{tail}") } else { format!("0{tail}") };
    let symbol = format!("\"{}\"", wb.region.currency);
    Ok(match f.get("category").as_str() {
        "General" => "General".into(),
        "Number" => plain,
        "Currency" => currency(wb, digits),
        "Accounting" => format!("_({symbol}* #,##0{tail}_);_({symbol}* (#,##0{tail});_({symbol}* \"-\"_);_(@_)"),
        "Date" => f.get("date"),
        "Time" => "hh:mm:ss".into(),
        "Percentage" => format!("0{tail}%"),
        "Fraction" => "# ?/?".into(),
        "Scientific" => format!("0{tail}E+00"),
        "Text" => "@".into(),
        _ => f.get("code"),
    })
}

/// The region's currency format with this many decimals.
pub(crate) fn currency(wb: &Workbook, digits: usize) -> String {
    let tail = if digits == 0 { String::new() } else { format!(".{}", "0".repeat(digits)) };
    wb.region.currency_format_int.replacen("#,##0", &format!("#,##0{tail}"), 1)
}

fn apply_format(p: &Place, f: &Form) -> Answer {
    let mut steps: Steps = Vec::new();
    if ["category", "decimals", "separator", "date", "code"].iter().any(|id| f.changed(id)) {
        // Typing a code is a choice of Custom.
        let code = if f.changed("code") && !f.changed("category") { f.get("code") } else { number_code(f, p.wb)? };
        steps.push(("home.numberFormat", json!({"code": code})));
    }
    let mut style = json!({});
    for (id, key, table) in [("h", "h", &HORIZONTAL[..]), ("v", "v", &VERTICAL[..])] {
        if f.changed(id) {
            style["align"][key] = json!(value_of(table, &f.get(id)));
        }
    }
    if f.changed("indent") {
        style["align"]["indent"] = json!(count(f, "indent", 0..=15)?);
    }
    if f.changed("rotation") {
        style["align"]["rotation"] = json!(count(f, "rotation", -90..=90)?);
    }
    for (part, id) in [
        ("align", "wrap"),
        ("align", "shrink"),
        ("font", "strike"),
        ("font", "bold"),
        ("font", "italic"),
        ("protection", "locked"),
        ("protection", "hidden"),
    ] {
        if f.changed(id) {
            style[part][id] = json!(f.on(id));
        }
    }
    if f.changed("underline") {
        style["font"]["underline"] = json!(if f.on("underline") { "Single" } else { "None" });
    }
    if style.as_object().is_some_and(|o| !o.is_empty()) {
        steps.push(("home.formatCells", json!({"style": style})));
    }
    if f.changed("font") {
        steps.push(("home.fontName", json!({"name": f.get("font")})));
    }
    if f.changed("size") {
        steps.push(("home.fontSize", json!({"size": size(&f.get("size"))?})));
    }
    if f.changed("color") {
        steps.push(("home.fontColor", json!({"color": colors::param(&f.get("color"))})));
    }
    if f.changed("fill") {
        steps.push(("home.fillColor", json!({"color": colors::param(&f.get("fill"))})));
    }
    if let Some(preset) = value_of(&BORDERS, &f.get("border")) {
        steps.push(("home.borders", json!({"preset": preset, "style": value_of(&LINES, &f.get("style")), "color": colors::param(&f.get("lines"))})));
    }
    if f.changed("merge") {
        steps.push((if f.on("merge") { "home.mergeCells" } else { "home.unmergeCells" }, json!({})));
    }
    Ok(steps)
}

/// A font size as typed.
pub(crate) fn size(text: &str) -> Result<f64, String> {
    text.replace(',', ".").parse().ok().filter(|v| (1.0..=409.0).contains(v)).ok_or_else(|| fill(tr("Enter {0} to {1}"), &["1", "409"]))
}

// ---- Page Setup ----

fn page_setup(p: &Place) -> Form {
    let v = &p.sh.print;
    let cm = |i: usize| f64::from(v.margins[i]) * 2.54;
    let paper = if PAPERS.contains(&v.paper.as_str()) { v.paper.as_str() } else { "A4" };
    let way = if v.orientation == Orientation::Landscape { "Landscape" } else { "Portrait" };
    let (wide, tall) = v.fit_to.unwrap_or((0, 0));
    let line = |l: Option<(u32, u32)>, name: fn(u32) -> String| l.map(|(a, b)| format!("{}:{}", name(a), name(b))).unwrap_or_default();
    let fields = vec![
        Field::choice("orientation", "Orientation", strings(&["Portrait", "Landscape"]), way),
        Field::choice("paper", "Paper size", strings(&PAPERS), paper),
        Field::text("scale", "Scale (%)", v.scale.to_string()),
        Field::text("wide", "Fit to pages wide", wide.to_string()),
        Field::text("tall", "Fit to pages tall", tall.to_string()),
        Field::note(tr("0 pages keeps the scale above.")),
        Field::number("left", "Left (cm)", cm(0)).half().tab(1),
        Field::number("right", "Right (cm)", cm(1)).half().tab(1),
        Field::number("top", "Top (cm)", cm(2)).half().tab(1),
        Field::number("bottom", "Bottom (cm)", cm(3)).half().tab(1),
        Field::check("centerH", "Centre across", v.center_h).tab(1),
        Field::check("centerV", "Centre down", v.center_v).tab(1),
        Field::text("header", "Header", v.header.clone()).tab(2),
        Field::text("footer", "Footer", v.footer.clone()).tab(2),
        Field::note(tr("&L left  &C center  &R right  &P page  &N pages  &D date  &F file")).tab(2),
        Field::text("area", "Print area", v.print_area.map(|r| r.a1()).unwrap_or_default()).tab(3),
        Field::text("rows", "Rows to repeat", line(v.title_rows, |r| (r + 1).to_string())).tab(3),
        Field::text("cols", "Columns to repeat", line(v.title_cols, col_to_letters)).tab(3),
        Field::check("gridlines", "Gridlines", v.gridlines).tab(3),
        Field::check("headings", "Row and column headings", v.headings).tab(3),
    ];
    Form::new("pageSetup", "Page Setup", fields, &OK).tabbed(&["Page", "Margins", "Header/Footer", "Sheet"])
}

fn apply_page(f: &Form) -> Answer {
    let mut steps: Steps = Vec::new();
    if f.changed("orientation") {
        steps.push(("pageLayout.orientation", json!({"orientation": f.get("orientation").to_lowercase()})));
    }
    // A sheet starts with the engine's paper, which the list may not have had.
    steps.push(("pageLayout.size", json!({"paper": f.get("paper")})));
    if ["scale", "wide", "tall"].iter().any(|id| f.changed(id)) {
        let (wide, tall) = (count(f, "wide", 0..=99)?, count(f, "tall", 0..=99)?);
        let fit = if (wide, tall) == (0, 0) { json!({"scale": count(f, "scale", 10..=400)?}) } else { json!({"width": wide, "height": tall}) };
        steps.push(("pageLayout.scaleToFit", fit));
    }
    let mut margins = json!({});
    for id in ["left", "right", "top", "bottom"] {
        if f.changed(id) {
            margins[id] = json!(f.num(id)?.clamp(0.0, 25.0) / 2.54);
        }
    }
    if margins != json!({}) {
        steps.push(("pageLayout.margins", margins));
    }
    if f.changed("centerH") || f.changed("centerV") {
        steps.push(("pageLayout.pageSetup", json!({"centerH": f.on("centerH"), "centerV": f.on("centerV")})));
    }
    if f.changed("header") || f.changed("footer") {
        steps.push(("pageLayout.headerFooter", json!({"header": f.get("header"), "footer": f.get("footer")})));
    }
    if f.changed("area") {
        steps.push(("pageLayout.printArea", if f.get("area").is_empty() { json!({"clear": true}) } else { json!({"range": f.get("area")}) }));
    }
    if f.changed("rows") || f.changed("cols") {
        steps.push(("pageLayout.printTitles", json!({"rows": f.get("rows"), "cols": f.get("cols")})));
    }
    for (id, command) in [("gridlines", "pageLayout.printGridlines"), ("headings", "pageLayout.printHeadings")] {
        if f.changed(id) {
            steps.push((command, json!({"on": f.on(id)})));
        }
    }
    Ok(steps)
}

// ---- Objects ----

/// The dialogs that check formulas; the error says why there is nothing to show.
pub(crate) fn review_form(s: &mut Session, name: &str) -> Result<Form, String> {
    review::form(s, name)
}

/// The dialog called `name` about a selected chart, picture or shape.
pub(crate) fn object_form(s: &Session, o: ObjRef, name: &str) -> Option<Form> {
    let p = place(s)?;
    let a = p.sh.object_anchor(o)?;
    if name == "objectSize" {
        let fields = vec![Field::number("width", "Width", f64::from(a.width)), Field::number("height", "Height", f64::from(a.height))];
        return Some(Form::new("objectSize", "Size", fields, &OK));
    }
    if name == "shapeText" {
        let shape = p.sh.shapes.iter().find(|x| x.id == o.id)?;
        return Some(Form::new("shapeText", "Edit Text", vec![Field::text("text", "Text", shape.text.clone())], &OK));
    }
    let chart = p.sh.charts.iter().find(|x| x.id == o.id)?;
    Some(match name {
        "trendline" => review::trendline_form(s, chart),
        "moveChart" => return review::move_form(s),
        "chartType" => {
            let fields = vec![pick("type", "Chart type", &CHARTS, "Column"), pick("subtype", "Sub-type", &SUBTYPES, "Clustered")];
            Form::new("chartType", "Chart Type", fields, &OK)
        }
        "chartOptions" => {
            let legend = name_of(&LEGENDS, &format!("{:?}", chart.legend));
            let fields = vec![
                Field::text("title", "Chart title", chart.title.clone().unwrap_or_default()),
                pick("legend", "Legend", &LEGENDS, legend),
                Field::check("labels", "Show values", chart.data_labels),
                Field::check("gridlines", "Gridlines", chart.gridlines),
                Field::text("xTitle", "Category axis title", chart.x_title.clone().unwrap_or_default()),
                Field::text("yTitle", "Value axis title", chart.y_title.clone().unwrap_or_default()),
            ];
            Form::new("chartOptions", "Chart Options", fields, &OK)
        }
        "chartData" => {
            let fields = vec![Field::text("range", "Data range", ""), Field::choice("rows", "Series in", strings(&["Columns", "Rows"]), "Columns")];
            Form::new("chartData", "Source Data", fields, &OK)
        }
        _ => return None,
    })
}

fn apply_object(s: &Session, f: &Form, button: usize, o: ObjRef) -> Answer {
    match f.name {
        "trendline" => return review::trendline(f, o, button),
        "moveChart" => return review::move_chart(s, f, o),
        _ => {}
    }
    let id = o.id;
    Ok(vec![match f.name {
        "objectSize" => {
            let side = |id: &str| f.num(id).map(|v| v.clamp(5.0, 5000.0));
            ("object.move", json!({"kind": o.kind.name(), "id": id, "width": side("width")?, "height": side("height")?}))
        }
        "shapeText" => ("shape.setText", json!({"id": id, "text": f.get("text")})),
        "chartType" => ("chart.changeType", chart_type(f, json!({"chart": id}))),
        "chartOptions" => {
            let legend = value_of(&LEGENDS, &f.get("legend"));
            (
                "chart.set",
                json!({
                    "chart": id, "title": f.get("title"), "legend": legend, "dataLabels": f.on("labels"), "gridlines": f.on("gridlines"),
                    "xTitle": f.get("xTitle"), "yTitle": f.get("yTitle"),
                }),
            )
        }
        _ => ("chart.selectData", json!({"chart": id, "range": f.get("range"), "byRows": f.get("rows") == "Rows"})),
    }])
}

/// The type of a chart, with a sub-type where the type has any.
fn chart_type(f: &Form, mut params: Json) -> Json {
    let kind = value_of(&CHARTS, &f.get("type")).unwrap_or("column");
    params["type"] = json!(kind);
    let sub = value_of(&SUBTYPES, &f.get("subtype")).unwrap_or("clustered");
    let fits = match kind {
        "column" | "bar" => sub != "markers",
        "area" => matches!(sub, "stacked" | "stacked100"),
        "line" => sub != "clustered",
        _ => false,
    };
    if fits {
        params["subtype"] = json!(sub);
    }
    params
}

// ---- Answers ----

/// The commands a dialog's button stands for. `Err` is a message to show in the dialog.
pub(crate) fn submit(s: &mut Session, f: &Form, button: usize, object: Option<ObjRef>) -> Answer {
    // These read the workbook through the engine, which needs the session to itself.
    if matches!(f.name, "pivotFields" | "pivotItems" | "pivotOptions" | "advancedFilter" | "consolidate" | "dataTable" | "scenarios") {
        return analysis::submit(s, f, button);
    }
    let on_object = matches!(f.name, "objectSize" | "shapeText" | "chartType" | "chartOptions" | "chartData" | "trendline" | "moveChart");
    if let Some(o) = object.filter(|_| on_object) {
        return apply_object(s, f, button, o);
    }
    if f.name == "watch" {
        let watched = review::references(s, "watch");
        let Some(p) = place(s) else { return Ok(Vec::new()) };
        return review::submit_watch(watched, &p, f, button);
    }
    let Some(p) = place(s) else { return Ok(Vec::new()) };
    match f.name {
        "formatCells" => apply_format(&p, f),
        "pageSetup" => apply_page(f),
        "conditional" => conditional(&p, f, button),
        "validation" => validation(&p, f, button),
        "chart" => chart(f),
        "sort" => sort(&p, f),
        "subtotal" => subtotal(&p, f),
        "pivot" => pivot(&p, f),
        _ => simple(&p, f, button),
    }
}

fn simple(p: &Place, f: &Form, button: usize) -> Answer {
    let text = |id: &str| f.get(id);
    let one = |id: &'static str, params: Json| Ok(vec![(id, params)]);
    match f.name {
        "pasteSpecial" => {
            let (what, operation) = (value_of(&PASTES, &text("what")), value_of(&OPERATIONS, &text("operation")));
            one("edit.pasteSpecial", json!({"what": what, "operation": operation, "skipBlanks": f.on("blanks"), "transpose": f.on("transpose")}))
        }
        "series" => {
            let mut params = json!({"direction": text("direction").to_lowercase(), "type": text("type").to_lowercase(), "dateUnit": text("unit").to_lowercase(), "step": f.num("step")?});
            if !text("stop").is_empty() {
                params["stop"] = json!(f.num("stop")?);
            }
            one("edit.fillSeries", params)
        }
        "insertCells" => one("home.insertCells", json!({"shift": value_of(&INSERTS, &text("shift"))})),
        "deleteCells" => one("home.deleteCells", json!({"shift": value_of(&DELETES, &text("shift"))})),
        "goto" => one("edit.goTo", json!({"reference": text("reference")})),
        "comment" if button == 1 || text("text").is_empty() => one("review.deleteComment", json!({})),
        "comment" => one("review.newNote", json!({"text": text("text")})),
        "link" if button == 1 => one("insert.link", json!({"remove": true})),
        "link" => one("insert.link", json!({"target": text("target")})),
        "symbol" => one("insert.symbol", json!({"char": text("char")})),
        "style" => one("home.cellStyle", json!({"name": text("style")})),
        "rowHeight" => one("home.rowHeight", json!({"points": f.num("size")?.clamp(0.0, 409.0)})),
        "columnWidth" => one("home.columnWidth", json!({"chars": f.num("size")?.clamp(0.0, 255.0)})),
        "renameSheet" => one("sheet.rename", json!({"name": text("name")})),
        "moveSheet" => {
            let to = p.wb.sheets.iter().position(|s| s.name == text("sheet")).unwrap_or(p.wb.sheets.len());
            // A sheet that moves right leaves its own place first.
            let to = if to > p.si && !f.on("copy") { to - 1 } else { to };
            one("sheet.move", json!({"to": to, "copy": f.on("copy")}))
        }
        "unhideSheet" => one("sheet.unhide", json!({"sheet": text("sheet")})),
        "deleteSheet" => one("home.deleteSheet", json!({})),
        "protect" | "unprotect" => {
            let id = if f.name == "protect" { "review.protectSheet" } else { "review.unprotectSheet" };
            one(id, if text("password").is_empty() { json!({}) } else { json!({"password": text("password")}) })
        }
        "zoom" => one("view.zoom", json!({"percent": count(f, "percent", 10..=400)?})),
        "properties" => {
            let ids = ["title", "subject", "author", "company", "keywords", "description"];
            one("file.properties", ids.iter().map(|id| ((*id).to_owned(), json!(text(id)))).collect::<serde_json::Map<_, _>>().into())
        }
        "shape" => {
            let mut params = json!({"kind": value_of(&SHAPES, &text("kind")), "text": text("text"), "at": p.at.a1()});
            if colors::rgb(&text("fill")).is_some() {
                params["fill"] = json!(text("fill"));
            }
            one("insert.shape", params)
        }
        "name" if button == 1 => one("formulas.deleteName", json!({"name": text("name")})),
        "name" => one("formulas.defineName", json!({"name": text("name"), "refersTo": canonical(&text("refers"), p.wb, p.si)?})),
        "textToColumns" => {
            let known = [("tab", "\t"), ("semicolon", ";"), ("comma", ","), ("space", " ")];
            let used: Vec<&str> = known.iter().filter(|(id, _)| f.on(id)).map(|(_, c)| *c).collect();
            let mut params = json!({"delimiters": used, "treatConsecutive": f.on("runs")});
            if !text("other").is_empty() {
                params["other"] = json!(text("other"));
            }
            one("data.textToColumns", params)
        }
        "goalSeek" => one("data.goalSeek", json!({"set": text("set"), "to": f.num("to")?, "changing": text("changing")})),
        _ => Ok(Vec::new()),
    }
}

/// A value typed in a dialog, as a formula operand: text gets quotes.
fn operand(p: &Place, text: &str) -> Result<Json, String> {
    if text.starts_with('=') {
        return canonical(text, p.wb, p.si).map(Json::from);
    }
    Ok(match gridcraft_core::parse::parse_input(&regional::typed(text, p.wb).0, p.wb.date_system).value {
        gridcraft_core::Value::Number(n) => json!(n),
        _ => json!(text),
    })
}

fn conditional(p: &Place, f: &Form, button: usize) -> Answer {
    if button == 1 {
        return Ok(vec![("home.clearRules", json!({}))]);
    }
    let kind = value_of(&RULES, &f.get("type")).unwrap_or("cellIs");
    let mut rule = json!({"type": kind});
    if kind != "dataBar" {
        rule["preset"] = json!(value_of(&LOOKS, &f.get("look")));
    }
    let value = f.get("value");
    if value.is_empty() && matches!(kind, "cellIs" | "expression" | "containsText") {
        return Err(tr("Enter a value").into());
    }
    match kind {
        "cellIs" => {
            rule["operator"] = json!(value_of(&COMPARISONS, &f.get("operator")));
            rule["value"] = operand(p, &value)?;
            if !f.get("value2").is_empty() {
                rule["value2"] = operand(p, &f.get("value2"))?;
            }
        }
        "expression" => rule["formula"] = json!(canonical(&value, p.wb, p.si)?),
        "containsText" => rule["text"] = json!(value),
        "top10" => rule["rank"] = json!(if value.is_empty() { 10 } else { count(f, "value", 1..=1000)? }),
        _ => {}
    }
    Ok(vec![("home.conditionalFormat", json!({"rule": rule}))])
}

fn validation(p: &Place, f: &Form, button: usize) -> Answer {
    let kind = value_of(&ALLOWED, &f.get("type")).unwrap_or("any");
    if button == 1 || kind == "any" {
        return Ok(vec![("data.validation", json!({"clear": true}))]);
    }
    let entry = |id: &str| -> Result<String, String> {
        let text = f.get(id);
        if text.starts_with('=') || kind == "custom" {
            return canonical(&text, p.wb, p.si);
        }
        Ok(match operand(p, &text)? {
            Json::Number(n) if kind != "list" => n.to_string(),
            _ => text,
        })
    };
    if f.get("formula1").is_empty() {
        return Err(tr("Enter a value").into());
    }
    let mut params = json!({"type": kind, "formula1": entry("formula1")?});
    if !matches!(kind, "list" | "custom") {
        params["operator"] = json!(value_of(&COMPARISONS, &f.get("operator")));
        if !f.get("formula2").is_empty() {
            params["formula2"] = json!(entry("formula2")?);
        }
    }
    if !f.get("message").is_empty() {
        params["errorMessage"] = json!(f.get("message"));
    }
    Ok(vec![("data.validation", params)])
}

const CHART_TRENDS: [(&str, &str); 6] = [
    ("None", ""),
    ("Linear", "linear"),
    ("Exponential", "exponential"),
    ("Logarithmic", "logarithmic"),
    ("Polynomial", "polynomial"),
    ("Power", "power"),
];

fn chart(f: &Form) -> Answer {
    let mut params = chart_type(f, json!({"range": f.get("range")}));
    if !f.get("title").is_empty() {
        params["title"] = json!(f.get("title"));
    }
    // Without a `chart`, the options go to the sheet's newest chart: the one just made.
    let legend = value_of(&LEGENDS, &f.get("legend"));
    let mut steps: Steps = vec![("insert.chart", params), ("chart.set", json!({"legend": legend, "dataLabels": f.on("labels")}))];
    if let Some(kind) = value_of(&CHART_TRENDS, &f.get("trendline")).filter(|k| !k.is_empty()) {
        steps.push(("chart.addElement", json!({"element": "trendline", "on": true, "type": kind, "displayEquation": f.on("equation")})));
    }
    Ok(steps)
}

fn sort(p: &Place, f: &Form) -> Answer {
    let mut keys = Vec::new();
    for (id, order) in [("column", "order"), ("column2", "order2"), ("column3", "order3")] {
        if let Some(c) = column(&f.get(id)) {
            keys.push(json!({"column": c, "order": if f.get(order) == "Descending" { "desc" } else { "asc" }}));
        }
    }
    Ok(vec![("data.sort", json!({"range": p.data().a1(), "header": f.on("header"), "keys": keys}))])
}

fn subtotal(p: &Place, f: &Form) -> Answer {
    let range = p.data().a1();
    let (Some(by), Some(on)) = (column(&f.get("column")).map(str::to_owned), column(&f.get("column2")).map(str::to_owned)) else {
        return Err(tr("Choose a column").into());
    };
    let function = value_of(&FUNCTIONS, &f.get("function"));
    Ok(vec![("data.subtotal", json!({"range": range, "groupBy": by, "function": function, "columns": [on], "header": true}))])
}

fn pivot(p: &Place, f: &Form) -> Answer {
    let field = |id: &str| f.get(id).split_once(": ").map(|(_, name)| name.to_owned()).filter(|n| !n.is_empty());
    let Some(value) = field("column3") else { return Err(tr("Choose a column").into()) };
    let source = format!("{}!{}", gridcraft_core::quote_sheet(&p.sh.name), absolute(p.data()));
    let list = |id: &str| field(id).into_iter().collect::<Vec<_>>();
    let values = json!([{"field": value, "func": value_of(&FUNCTIONS, &f.get("function"))}]);
    Ok(vec![("insert.pivotTable", json!({"source": source, "rows": list("column"), "columns": list("column2"), "values": values}))])
}

// ---- Filter lists ----

pub(crate) const FILTERS: [&str; 5] = ["(All)", "(Top 10...)", "(Custom...)", "(Blanks)", "(NonBlanks)"];
/// Most values a filter or pick list shows.
const LISTED: usize = 1000;

/// Different texts of a column, in order.
pub(crate) fn texts(wb: &Workbook, sh: &Sheet, col: u32, rows: std::ops::RangeInclusive<u32>) -> Vec<String> {
    let last = sh.used_range().map_or(0, |u| u.end.row).min(*rows.end());
    let mut seen = std::collections::HashSet::new();
    let mut all: Vec<(Option<f64>, String)> = Vec::new();
    for row in *rows.start()..=last {
        let at = CellRef::new(row, col);
        let text = display::cell_text(wb, sh, at);
        if !text.is_empty() && seen.insert(text.clone()) {
            all.push((sh.value(at).as_f64(), text));
            if all.len() == LISTED {
                break;
            }
        }
    }
    all.sort_by(|(a, x), (b, y)| match (a, b) {
        (Some(a), Some(b)) => a.total_cmp(b),
        _ => b.is_some().cmp(&a.is_some()).then_with(|| x.to_lowercase().cmp(&y.to_lowercase())),
    });
    all.into_iter().map(|(_, text)| text).collect()
}

const TESTS: [(&str, &str); 6] = [
    ("equal to", "="),
    ("not equal to", "<>"),
    ("greater than", ">"),
    ("less than", "<"),
    ("greater than or equal to", ">="),
    ("less than or equal to", "<="),
];

pub(crate) fn custom_filter(top: bool) -> Form {
    if top {
        let fields = vec![
            Field::choice("way", "Show", strings(&["Top", "Bottom"]), "Top"),
            Field::text("count", "Items", "10"),
            Field::check("percent", "Percent", false),
        ];
        return Form::new("filterTop", "Top 10 AutoFilter", fields, &OK);
    }
    let fields = vec![
        pick("op", "Show rows", &TESTS, "equal to"),
        Field::text("value", "Value", ""),
        Field::choice("join", "", strings(&["And", "Or"]), "And"),
        pick("op2", "Show rows", &TESTS, "equal to"),
        Field::text("value2", "Value", ""),
        Field::note(tr("? stands for one character and * for any.")),
    ];
    Form::new("filterCustom", "Custom AutoFilter", fields, &OK)
}

/// The criterion of a custom filter form.
pub(crate) fn filter(f: &Form) -> Result<Json, String> {
    if f.name == "filterTop" {
        return Ok(json!({"top": {"count": count(f, "count", 1..=500)?, "bottom": f.get("way") == "Bottom", "percent": f.on("percent")}}));
    }
    let op = |id: &str| value_of(&TESTS, &f.get(id));
    let mut custom = json!({"op": op("op"), "value": f.get("value")});
    if !f.get("value2").is_empty() {
        custom["op2"] = json!(op("op2"));
        custom["value2"] = json!(f.get("value2"));
        custom["and"] = json!(f.get("join") == "And");
    }
    Ok(json!({"custom": custom}))
}

// ---- Spelling ----

/// The next misspelled word, or `None` when nothing is left.
fn spelling(s: &mut Session) -> Option<Form> {
    let v = s.execute("review.spelling", json!({})).ok()?;
    let issue = v["issues"].as_array()?.first()?.clone();
    let (word, cell) = (issue["word"].as_str()?, issue["cell"].as_str()?);
    let items: Vec<String> = issue["suggestions"].as_array().into_iter().flatten().filter_map(|i| i.as_str().map(str::to_owned)).collect();
    let first = items.first().cloned().unwrap_or_else(|| word.to_owned());
    let fields = vec![
        Field::note(format!("{}:  {word}  ({cell})", tr("Not in the dictionary"))),
        Field::text("word", "Change to", first),
        Field::list("list", items, None, 6),
        Field::hidden("from", word),
        Field::hidden("cell", cell),
    ];
    Some(Form::new("spelling", "Spelling", fields, &["Change", "Change All", "Add", "Close"]))
}

/// The commands of a spelling button: change, change all or learn the word.
pub(crate) fn respell(f: &Form, button: usize) -> Steps {
    match button {
        0 | 1 => vec![("review.changeSpelling", json!({"cell": f.get("cell"), "word": f.get("from"), "to": f.get("word"), "all": button == 1}))],
        _ => vec![("review.addToDictionary", json!({"word": f.get("from")}))],
    }
}

/// The text to edit in a cell, with the region's separators.
pub(crate) fn cell_input(wb: &Workbook, si: usize, sh: &Sheet, at: CellRef) -> String {
    local(&regional::edit_text(wb, sh, at), wb, si)
}

#[cfg(test)]
mod tests {
    use super::{FILTERS, Json, build, custom_filter, json, object_form, review_form, submit};
    use crate::app::execute;
    use crate::canvas::Canvas;
    use crate::form::Form;
    use gridcraft_engine::{EngineError, Session};

    /// Every dialog of the menus, with the button that applies it.
    const DIALOGS: [&str; 41] = [
        "advancedFilter",
        "consolidate",
        "dataTable",
        "scenarios",
        "solver",
        "formatCells",
        "pasteSpecial",
        "series",
        "insertCells",
        "deleteCells",
        "goto",
        "comment",
        "link",
        "symbol",
        "conditional",
        "style",
        "sort",
        "subtotal",
        "pivot",
        "validation",
        "textToColumns",
        "goalSeek",
        "chart",
        "rowHeight",
        "columnWidth",
        "renameSheet",
        "moveSheet",
        "deleteSheet",
        "protect",
        "unprotect",
        "zoom",
        "pageSetup",
        "print",
        "properties",
        "shape",
        "name",
        "function",
        "find",
        "replace",
        "keys",
        "about",
    ];

    fn session() -> Session {
        let mut s = Session::new();
        s.prefs.sheets_in_new_workbook = 3;
        s.new_workbook();
        let values = json!([["Kota", "Bulan", "Jumlah"], ["Solo", "Jan", 5], ["Solo", "Feb", 7], ["Tegal", "Jan", 9]]);
        s.execute("range.setValues", json!({"range": "A1", "values": values})).expect("values");
        s.execute("selection.set", json!({"range": "A1"})).expect("a selection");
        s
    }

    fn set(f: &mut Form, id: &str, value: &str) {
        f.field(id).unwrap_or_else(|| panic!("no field {id}")).set(value.to_owned());
    }

    fn apply(s: &mut Session, f: &Form) {
        let steps = submit(s, f, 0, None).unwrap_or_else(|e| panic!("{}: {e}", f.name));
        execute(s, &steps, true).unwrap_or_else(|e| panic!("{}: {e} {steps:?}", f.name));
    }

    #[test]
    fn dialogs_open_and_their_answers_are_commands_the_engine_takes() {
        // What to fill in first, for dialogs that have nothing to do as they open.
        let filled = |name: &str| match name {
            "goto" => vec![("reference", "B2")],
            "comment" => vec![("text", "Periksa")],
            "link" => vec![("target", "https://example.com/")],
            "conditional" | "goalSeek" => vec![("value", "6")],
            "validation" => vec![("formula1", "a,b")],
            "name" => vec![("name", "Data_1")],
            "consolidate" => vec![("source1", "B1:C4")],
            "dataTable" => vec![("range", "E1:F2"), ("columnInput", "H1")],
            "scenarios" => vec![("name", "Base")],
            _ => vec![],
        };
        for name in DIALOGS.iter().filter(|n| !matches!(**n, "goalSeek" | "pasteSpecial" | "unprotect" | "find" | "replace" | "solver")) {
            let mut s = session();
            let mut form = build(&mut s, name).unwrap_or_else(|| panic!("no dialog {name}"));
            filled(name).into_iter().for_each(|(id, v)| set(&mut form, id, v));
            apply(&mut s, &form);
        }
    }

    #[test]
    fn indonesian_dialogs_are_whole_and_fit() {
        let words = crate::lang::tests::indonesian();
        let canvas = Canvas::new(1, 1);
        let mut s = session();
        let mut forms: Vec<Form> = DIALOGS.iter().map(|n| build(&mut s, n).unwrap_or_else(|| panic!("no dialog {n}"))).collect();
        forms.extend([custom_filter(true), custom_filter(false)]);
        s.execute("insert.chart", json!({"range": "A1:C4"})).expect("a chart");
        s.execute("cell.set", json!({"cell": "E5", "input": "=1/0"})).expect("an error");
        s.execute("selection.set", json!({"range": "E5"})).expect("a selection");
        forms.extend(["evaluate", "watch", "errors"].map(|n| review_form(&mut s, n).unwrap_or_else(|e| panic!("{n}: {e}"))));
        forms.push(crate::preview::form(&mut s, 1, (300, 300)).expect("a page"));
        s.execute("insert.shape", json!({"kind": "ellipse"})).expect("a shape");
        for o in crate::objects::all(s.active().and_then(|d| d.wb.active()).expect("a sheet")) {
            let names = ["objectSize", "shapeText", "chartType", "chartOptions", "chartData", "trendline", "moveChart"];
            forms.extend(names.iter().filter_map(|n| object_form(&s, o, n)));
        }
        let made = json!({"source": "Sheet1!A1:C4", "destination": "Sheet1!H1", "rows": ["Kota"], "values": [{"field": "Jumlah"}]});
        s.execute("insert.pivotTable", made).expect("a report");
        s.execute("selection.set", json!({"range": "H1"})).expect("a selection");
        forms.extend(["pivotFields", "pivotItems", "pivotOptions"].map(|n| build(&mut s, n).unwrap_or_else(|| panic!("no dialog {n}"))));
        let mut wrong = Vec::new();
        for form in &forms {
            for (text, room) in form.words() {
                match words.get(text) {
                    None => wrong.push(format!("{}: not translated: {text}", form.name)),
                    Some(shown) if canvas.width(shown, false) > room => {
                        wrong.push(format!("{}: {shown} needs {} of {room}", form.name, canvas.width(shown, false)))
                    }
                    _ => {}
                }
            }
        }
        wrong.extend(FILTERS.iter().filter(|t| !words.contains_key(**t)).map(|t| (*t).to_owned()));
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    #[test]
    fn format_cells_changes_only_what_was_changed_in_one_undo_step() {
        let mut s = session();
        let mut f = build(&mut s, "formatCells").expect("a dialog");
        assert!(submit(&mut s, &f, 0, None).is_ok_and(|steps| steps.is_empty()), "an untouched dialog changes nothing");
        for (id, v) in [("category", "Number"), ("decimals", "1"), ("h", "Center"), ("size", "14"), ("fill", "#3366FF"), ("border", "All")] {
            set(&mut f, id, v);
        }
        let undo = s.active().map(|d| d.undo.len());
        apply(&mut s, &f);
        let d = s.active().expect("a workbook");
        let st = d.wb.styles.get(d.wb.active().expect("a sheet").style_id(d.selection.active)).clone();
        assert_eq!((st.num_fmt.as_str(), st.font.size, st.font.bold), ("#,##0.0", 14.0, false));
        assert_eq!(Some(d.undo.len()), undo.map(|n| n + 1));
        set(&mut f, "rotation", "tegak");
        assert!(submit(&mut s, &f, 0, None).is_err());
    }

    #[test]
    fn replacing_data_asks_first() {
        let mut s = session();
        s.execute("selection.set", json!({"range": "A1:A4"})).expect("a selection");
        let moved = s.execute("range.move", json!({"range": "A1:A2", "to": "B1"}));
        assert!(matches!(moved, Err(EngineError::Confirm(_))));
        let steps = vec![("range.move", json!({"range": "A1:A2", "to": "B1"}))];
        assert!(execute(&mut s, &steps, true).is_ok_and(|v| v != Json::Bool(false)));
    }
}
