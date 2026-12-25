//! A workbook written as .ods and read again says the same.

use std::sync::Arc;

use gridcraft_core::{CellError, CellRef, RangeRef, Value};
use gridcraft_model::{
    Alignment, AutoFilter, BorderLine, BorderStyle, Cell, Color, Comment, DefinedName, Fill, Formula, HAlign, Hyperlink, LineInfo, NumFmt,
    Orientation, PasswordHash, Sheet, SheetProtection, Style, Underline, VAlign, Visibility, Workbook,
};

use crate::{FunctionInfo, ods_omissions, read_ods, write_ods};

fn at(a1: &str) -> CellRef {
    CellRef::parse(a1).unwrap()
}
fn range(a1: &str) -> RangeRef {
    RangeRef::parse(a1).unwrap()
}
fn round(wb: &Workbook) -> Workbook {
    let bytes = write_ods(wb, FunctionInfo::default(), &|v, _| format!("{v:?}")).unwrap();
    let (back, report) = read_ods(&bytes).unwrap();
    assert!(report.warnings.is_empty(), "{:?}", report.warnings);
    back
}
fn sheet(wb: &mut Workbook, i: usize) -> &mut Sheet {
    wb.sheet_mut(i).unwrap()
}
fn formula(text: &str) -> Formula {
    Formula::from_expr(gridcraft_formula::parse(text).unwrap())
}
fn note(author: &str, text: &str) -> Comment {
    Comment {
        uid: Default::default(),
        author: author.into(),
        text: text.into(),
        replies: vec![],
        other_threads: vec![],
        threaded: false,
        resolved: false,
        visible: false,
        dates: vec![],
        note_box: None,
        preserved_note_text: None,
    }
}
fn styled(change: impl FnOnce(&mut Style)) -> Style {
    let mut s = Style::default();
    change(&mut s);
    s
}

#[test]
fn values_and_formulas_survive() {
    let mut wb = Workbook::new();
    let mut second = Sheet::new("It's 2");
    second.set_cell(at("B2"), Cell::value(Value::Number(5.0)));
    wb.sheets.push(Arc::new(second));
    let values = [
        ("A1", Value::Number(0.1 + 0.2)),
        ("A2", Value::Bool(true)),
        ("A3", Value::Error(CellError::NA)),
        ("A4", Value::from("  two  spaces\tand\nlines <&> \u{e9}")),
        ("A5", Value::from("12")),
        ("C900", Value::Number(-1e300)),
    ];
    for (a, v) in &values {
        sheet(&mut wb, 0).set_cell(at(a), Cell::value(v.clone()));
    }
    let formulas = [
        ("B1", "SUM(A1:A2,'It''s 2'!$B$2)", Value::Number(5.3)),
        ("B2", "IF(A2,\"yes\",\"no\")", Value::from("yes")),
        ("B3", "A3", Value::Error(CellError::NA)),
        ("B4", "A2", Value::Bool(true)),
    ];
    for (a, f, v) in &formulas {
        sheet(&mut wb, 0).set_cell(at(a), Cell { value: v.clone(), formula: Some(Arc::new(formula(f))), ..Cell::default() });
    }
    let mut array = formula("A1:A2*2");
    array.array = Some(range("D1:D2"));
    sheet(&mut wb, 0).set_cell(at("D1"), Cell { value: Value::Number(0.6), formula: Some(Arc::new(array)), ..Cell::default() });
    let mut spilled = formula("A1:A2*3");
    spilled.dynamic = true;
    sheet(&mut wb, 0).set_cell(at("F1"), Cell { value: Value::Number(0.9), formula: Some(Arc::new(spilled)), ..Cell::default() });
    sheet(&mut wb, 0).spill_ranges.insert(at("F1"), range("F1:F2"));
    sheet(&mut wb, 0).spill.insert(at("F2"), Value::Number(3.0));

    let back = round(&wb);
    let s = &back.sheets[0];
    assert_eq!(back.sheets[1].name, "It's 2");
    for (a, v) in &values {
        assert_eq!(&s.value(at(a)), v, "{a}");
        assert!(s.cell(at(a)).unwrap().formula.is_none(), "{a}");
    }
    for (a, f, v) in &formulas {
        let c = s.cell(at(a)).unwrap();
        assert_eq!((c.formula.as_ref().unwrap().text.as_ref(), &c.value), (*f, v), "{a}");
    }
    assert_eq!(s.cell(at("D1")).unwrap().formula.as_ref().unwrap().array, Some(range("D1:D2")));
    let f1 = s.cell(at("F1")).unwrap().formula.clone().unwrap();
    assert!(f1.dynamic && f1.array.is_none());
    assert_eq!(s.spill_ranges.get(&at("F1")), Some(&range("F1:F2")));
    assert_eq!(s.spill.get(&at("F2")), Some(&Value::Number(3.0)));
    assert!(s.cell(at("F2")).is_none(), "a spilled value is no constant");
}

#[test]
fn cell_formats_survive() {
    let line = |style| BorderLine { style, color: Color::Rgb(0x112233) };
    let styles = [
        styled(|s| {
            s.font.name = "Liberation Serif".into();
            s.font.minor = false;
            s.font.size = 14.5;
            (s.font.bold, s.font.italic, s.font.strike) = (true, true, true);
            s.font.underline = Underline::Double;
            s.font.color = Color::Rgb(0xC00000);
        }),
        styled(|s| s.fill = Fill::solid(Color::Rgb(0xFFFF00))),
        styled(|s| s.borders.left = line(BorderStyle::Thin)),
        styled(|s| {
            s.borders.top = line(BorderStyle::Medium);
            s.borders.bottom = line(BorderStyle::Double);
            s.borders.right = line(BorderStyle::Dashed);
            s.borders.diag_up = line(BorderStyle::Thick);
        }),
        styled(|s| s.align = Alignment { h: HAlign::Center, v: VAlign::Top, wrap: true, rotation: 45, ..Alignment::default() }),
        styled(|s| s.align = Alignment { h: HAlign::Left, indent: 3, v: VAlign::Center, ..Alignment::default() }),
        styled(|s| s.align = Alignment { rotation: 255, shrink: true, ..Alignment::default() }),
        styled(|s| (s.protection.locked, s.protection.hidden) = (false, true)),
        styled(|s| s.num_fmt = NumFmt::new("[$Rp]#,##0.00")),
        styled(|s| s.num_fmt = NumFmt::new("dd/mm/yyyy")),
    ];
    let mut wb = Workbook::new();
    let mut ids = vec![];
    for (i, style) in styles.iter().enumerate() {
        let id = wb.styles.intern(style.clone());
        ids.push(id);
        // Once with a value and once without.
        sheet(&mut wb, 0).set_cell(CellRef::new(i as u32, 0), Cell::styled(Value::Number(1.0), id));
        sheet(&mut wb, 0).set_cell(CellRef::new(i as u32, 3), Cell::styled(Value::Empty, id));
    }
    let back = round(&wb);
    for (i, style) in styles.iter().enumerate() {
        for col in [0, 3] {
            let cell = back.sheets[0].cell(CellRef::new(i as u32, col)).unwrap();
            assert_eq!(back.styles.get(cell.style), style, "style {i}, column {col}");
        }
    }
    assert_eq!(back.styles.get(Default::default()), wb.styles.get(Default::default()));
}

#[test]
fn rows_and_columns_survive() {
    let mut wb = Workbook::new();
    let yellow = wb.styles.intern(styled(|s| s.fill = Fill::solid(Color::Rgb(0xFFFF00))));
    let s = sheet(&mut wb, 0);
    s.set_cell(at("B2"), Cell::value(Value::Number(1.0)));
    s.cols.insert(1, LineInfo { size: Some(150.0), custom: true, ..LineInfo::default() });
    s.cols.insert(2, LineInfo { style: Some(yellow), ..LineInfo::default() });
    s.cols.insert(5, LineInfo { hidden: true, outline: 1, ..LineInfo::default() });
    s.rows.insert(3, LineInfo { size: Some(40.0), custom: true, ..LineInfo::default() });
    s.rows.insert(4, LineInfo { style: Some(yellow), ..LineInfo::default() });
    s.rows.insert(6, LineInfo { hidden: true, outline: 2, ..LineInfo::default() });
    s.merges.push(range("B2:C3"));
    s.print.row_breaks.push(9);
    s.print.title_rows = Some((0, 1));
    let back = round(&wb);
    let (was, now) = (&wb.sheets[0], &back.sheets[0]);
    assert_eq!(now.merges, was.merges);
    assert_eq!(now.print.row_breaks, was.print.row_breaks);
    assert_eq!(now.print.title_rows, was.print.title_rows);
    assert_eq!((now.default_col_width, now.default_row_height), (was.default_col_width, was.default_row_height));
    let yellow = &wb.styles.get(yellow).fill;
    for a in ["C1", "C500", "A5", "Z5"] {
        assert_eq!(&back.styles.get(now.inherited_style_id(at(a))).fill, yellow, "{a}");
    }
    assert!(now.cells.len() < 5, "whole lines hold no cells of their own: {}", now.cells.len());
    for (was, now) in [(&was.cols, &now.cols), (&was.rows, &now.rows)] {
        let plain = |m: &std::collections::BTreeMap<u32, LineInfo>| -> Vec<_> {
            m.iter().map(|(i, l)| (*i, l.size, l.custom, l.hidden, l.outline)).filter(|l| l.1.is_some() || l.3 || l.4 > 0).collect()
        };
        assert_eq!(plain(was), plain(now));
    }
}

#[test]
fn names_notes_links_and_setup_survive() {
    let mut wb = Workbook::new();
    wb.sheets.push(Arc::new(Sheet::new("Hidden one")));
    sheet(&mut wb, 1).visibility = Visibility::Hidden;
    for (name, scope, formula) in [("Rate", None, "0.25"), ("Area", None, "Sheet1!$A$1:$B$9"), ("Local", Some(0), "Sheet1!$C$1")] {
        wb.names_mut().push(DefinedName { name: name.into(), scope, formula: formula.into(), comment: String::new(), hidden: false });
    }
    wb.protected_structure = true;
    wb.structure_password = Some(PasswordHash::new_sha256_digest("secret"));
    wb.props.title = "A & B".into();
    let s = sheet(&mut wb, 0);
    s.comments.insert(at("A1"), note("Ann", "first\nsecond"));
    for (a, target, external) in [("A2", "https://example.com/?a=1&b=2", true), ("A3", "'Hidden one'!B2", false)] {
        s.set_cell(at(a), Cell::value(Value::from("link")));
        s.hyperlinks.insert(at(a), Hyperlink { target: target.into(), tooltip: None, external, auto_pasted: false });
    }
    s.tab_color = Some(Color::Rgb(0x00FF00));
    s.autofilter = Some(AutoFilter { range: range("A1:C9"), criteria: vec![] });
    s.protection = Some(SheetProtection { password: Some(PasswordHash::new_sha256_digest("pw")), insert_rows: true, ..SheetProtection::default() });
    s.set_frozen_panes(Some((2, 1)));
    s.zoom = 130;
    s.show_gridlines = false;
    s.view_active = at("D7");
    s.print.orientation = Orientation::Landscape;
    s.print.paper = "A4".into();
    s.print.print_area = Some(range("A1:F20"));
    s.print.fit_to = Some((1, 0));
    s.print.header = "&LLeft&CPage &P of &N".into();
    s.print.footer = "&R&A".into();
    s.print.margins = [0.5, 0.5, 1.0, 1.25, 0.3, 0.4];
    s.print.center_h = true;
    let back = round(&wb);
    let (was, now) = (&wb.sheets[0], &back.sheets[0]);
    let names = |wb: &Workbook| -> Vec<_> { wb.names.iter().map(|n| (n.name.clone(), n.scope, n.formula.clone())).collect() };
    let mut expected = names(&wb);
    expected.sort();
    let mut got = names(&back);
    got.sort();
    assert_eq!(got, expected);
    assert_eq!(back.sheets[1].visibility, Visibility::Hidden);
    assert!(back.protected_structure && back.structure_password.as_ref().unwrap().verify("secret").unwrap());
    assert!(now.protection.as_ref().unwrap().password.as_ref().unwrap().verify("pw").unwrap());
    assert!(now.protection.as_ref().unwrap().insert_rows && !now.protection.as_ref().unwrap().insert_columns);
    assert_eq!(back.props.title, "A & B");
    let note = &now.comments[&at("A1")];
    assert_eq!((note.author.as_str(), note.text.as_str()), ("Ann", "first\nsecond"));
    assert_eq!(now.hyperlinks, was.hyperlinks);
    assert_eq!(now.tab_color, was.tab_color);
    assert_eq!(now.autofilter, was.autofilter);
    assert_eq!(now.freeze, was.freeze);
    assert_eq!((now.zoom, now.show_gridlines, now.view_active), (was.zoom, was.show_gridlines, was.view_active));
    assert_eq!(now.print, was.print);
}

/// What an .ods file is not given is said, and a plain workbook loses nothing.
#[test]
fn omissions_name_what_is_left_out() {
    let mut wb = Workbook::new();
    assert!(ods_omissions(&wb).is_empty());
    sheet(&mut wb, 0).autofilter = Some(AutoFilter {
        range: range("A1:B3"),
        criteria: vec![(0, gridcraft_model::FilterCriterion::Values { values: vec!["a".into()], blanks: false, identities: vec![] })],
    });
    assert_eq!(ods_omissions(&wb), ["filter criteria"]);
}

/// No value anywhere in the file makes the reader panic, or keep more than its budget.
#[test]
fn hostile_attributes_are_survived() {
    let mut wb = Workbook::new();
    wb.names_mut().push(DefinedName { name: "N".into(), scope: None, formula: "Sheet1!$A$1".into(), comment: String::new(), hidden: false });
    let id = wb.styles.intern(styled(|s| s.num_fmt = NumFmt::new("[<5]0.0;[Red]# ?/?")));
    let s = sheet(&mut wb, 0);
    let mut array = formula("A1:A2*2");
    array.array = Some(range("D1:D2"));
    s.set_cell(at("D1"), Cell { value: Value::Number(1.0), formula: Some(Arc::new(array)), style: id, ..Cell::default() });
    s.set_cell(at("A5"), Cell::value(Value::from(" a  b")));
    s.comments.insert(at("B2"), note("a", "b"));
    s.merges.push(range("F1:G2"));
    s.cols.insert(3, LineInfo { size: Some(90.0), custom: true, hidden: true, outline: 2, ..LineInfo::default() });
    s.rows.insert(3, LineInfo { size: Some(90.0), custom: true, outline: 1, ..LineInfo::default() });
    s.print.title_rows = Some((0, 1));
    s.print.header = "&CPage &P".into();
    s.set_frozen_panes(Some((2, 1)));
    s.autofilter = Some(AutoFilter { range: range("A1:C9"), criteria: vec![] });
    let bytes = write_ods(&wb, FunctionInfo::default(), &|v, _| format!("{v:?}")).unwrap();
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut part = |name: &str| std::io::read_to_string(zip.by_name(name).unwrap()).unwrap();
    let parts: Vec<(&str, String)> = ["content.xml", "styles.xml", "settings.xml"].into_iter().map(|n| (n, part(n))).collect();
    let mime = b"application/vnd.oasis.opendocument.spreadsheet";
    let mut read = 0;
    for (i, (name, xml)) in parts.iter().enumerate() {
        // Every quoted value past the namespaces, one at a time.
        let from = xml.find("office:version").unwrap();
        let quotes: Vec<usize> = xml.match_indices('"').map(|(i, _)| i).filter(|i| *i > from).collect();
        for q in quotes.as_chunks::<2>().0 {
            for bad in ["", "4294967295", "-1", "1048576", "1e308in", "of:=[.", "$.$", "\u{e9}"] {
                let mut files: Vec<(&str, &[u8])> = vec![("mimetype", mime)];
                let changed = format!("{}{bad}{}", &xml[..=q[0]], &xml[q[1]..]);
                files.extend(parts.iter().enumerate().map(|(j, (n, x))| (*n, if i == j { changed.as_bytes() } else { x.as_bytes() })));
                read += usize::from(read_ods(&super::make_zip(&files)).is_ok());
            }
        }
        assert!(read > 0, "{name}");
    }
}
