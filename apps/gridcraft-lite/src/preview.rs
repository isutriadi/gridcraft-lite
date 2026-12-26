//! Print Preview: one page drawn small, as the sheet's page setup lays it out.
use gridcraft_core::{CellRef, MAX_COLS, MAX_ROWS, RangeRef};
use gridcraft_engine::{Selection, Session};
use gridcraft_model::{PrintSettings, Sheet};
use serde_json::{Value as Json, json};

use crate::canvas::{Canvas, INK, R};
use crate::form::{Field, Form};
use crate::grid::Grid;
use crate::lang::{fill, tr};
use crate::objects::Objects;
use crate::paint::Scene;

const PAPER: u32 = 0xffffff;

/// The dialog showing page `page` in at most `room` pixels.
pub(crate) fn form(s: &mut Session, page: usize, room: (i32, i32)) -> Result<Form, String> {
    let found = s.execute("file.printPreview", json!({"sheets": "active"})).map_err(|e| crate::app::told(&e))?;
    let pages = found["pageList"].as_array().map(Vec::as_slice).unwrap_or_default();
    let page = page.clamp(1, pages.len().max(1));
    let Some(one) = pages.get(page - 1) else { return Err(tr("There is nothing to print").into()) };
    let (pixels, width) = draw(s, one, pages.len(), room).ok_or_else(|| tr("There is nothing to print").to_owned())?;
    let count = fill(tr("Page {0} of {1}"), &[&page.to_string(), &pages.len().to_string()]);
    let fields = vec![Field::hidden("page", &page.to_string()), Field::picture(pixels, width), Field::note(count)];
    Ok(Form::new("preview", "Print Preview", fields, &["Previous", "Next", "Print...", "Close"]))
}

/// The text of a header or footer's left, centre and right part.
fn sections(code: &str, page: &str, pages: &str, sheet: &str) -> [String; 3] {
    let mut parts = [String::new(), String::new(), String::new()];
    let mut at = 1;
    let mut chars = code.chars();
    while let Some(c) = chars.next() {
        let text = if c == '&' {
            match chars.next() {
                Some('L') => {
                    at = 0;
                    continue;
                }
                Some('C') => {
                    at = 1;
                    continue;
                }
                Some('R') => {
                    at = 2;
                    continue;
                }
                Some('P') => page.to_owned(),
                Some('N') => pages.to_owned(),
                Some('A') => sheet.to_owned(),
                Some('&') => "&".to_owned(),
                _ => continue,
            }
        } else {
            c.to_string()
        };
        if let Some(part) = parts.get_mut(at) {
            part.push_str(&text);
        }
    }
    parts
}

/// The page as pixels, and how many make a row.
fn draw(s: &Session, one: &Json, pages: usize, room: (i32, i32)) -> Option<(Vec<u32>, i32)> {
    let d = s.active()?;
    let si = d.sheet_index();
    let sh = d.wb.sheet(si)?;
    let set: &PrintSettings = &sh.print;
    let range = RangeRef::parse(one["range"].as_str()?)?;
    let (pw, ph) = (one["width"].as_f64()?, one["height"].as_f64()?);
    if pw < 1.0 || ph < 1.0 {
        return None;
    }
    // Pixels for each point of paper.
    let k = (f64::from(room.0.max(60)) / pw).min(f64::from(room.1.max(60)) / ph);
    let mut c = Canvas::new((pw * k) as i32, (ph * k) as i32);
    c.fill(c.bounds(), PAPER);
    let margin = |i: usize| (f64::from(set.margins.get(i).copied().unwrap_or(0.0)) * 72.0 * k) as i32;
    let body = R::new(margin(0), margin(2), c.w - margin(0) - margin(1), c.h - margin(2) - margin(3));

    let mut shown = Sheet::clone(sh);
    // Sheet pixels are three quarters of a point.
    shown.zoom = (one["scale"].as_f64().unwrap_or(100.0) * k * 0.75).round().clamp(10.0, 400.0) as u16;
    shown.show_gridlines = set.gridlines;
    shown.show_headings = set.headings;
    shown.freeze = set.title_rows.filter(|(_, last)| range.start.row > *last).map(|(_, last)| (last + 1, 0));
    let mut g = Grid::new();
    (g.rows.first, g.cols.first) = (range.start.row, range.start.col);
    g.fit(&shown, body);
    // The room the page's cells take, to centre them and to cut off the next page's.
    let size = |g: &Grid| (g.cell(range.end).right() - body.x, g.cell(range.end).bottom() - body.y);
    let (w, h) = size(&g);
    let at = (body.x + if set.center_h { (body.w - w).max(0) / 2 } else { 0 }, body.y + if set.center_v { (body.h - h).max(0) / 2 } else { 0 });
    let area = R::new(at.0, at.1, w.min(body.w), h.min(body.h));
    g.fit(&shown, area);
    let away = CellRef::new(MAX_ROWS - 1, MAX_COLS - 1);
    let sel = Selection { active: away, anchor: away, ranges: vec![RangeRef::cell(away)] };
    let scene = Scene { wb: &d.wb, si, sh: &shown, sel: &sel, copied: Vec::new(), refs: Vec::new(), target: None, arrows: &[] };
    c.clip(area);
    g.draw(&mut c, &scene, false);
    if !set.draft {
        Objects::default().draw(&mut c, &g, &d.wb, si, None);
    }
    c.clip(c.bounds());

    let number = one["page"].to_string();
    let total = pages.to_string();
    for (code, y) in [(&set.header, margin(4)), (&set.footer, c.h - margin(5) - 12)] {
        let [left, middle, right] = sections(code, &number, &total, &sh.name);
        c.text(margin(0), y, &left, INK);
        let w = c.width(&middle, false);
        c.text((c.w - w) / 2, y, &middle, INK);
        let w = c.width(&right, false);
        c.text(c.w - margin(1) - w, y, &right, INK);
    }
    Some((c.px, c.w))
}

#[cfg(test)]
mod tests {
    use super::{form, sections};
    use gridcraft_engine::Session;
    use serde_json::json;

    #[test]
    fn header_codes_fill_their_parts() {
        assert_eq!(sections("&LA&CPage &P of &N&R&A", "2", "3", "S"), ["A", "Page 2 of 3", "S"].map(String::from));
    }

    #[test]
    fn a_page_is_drawn_to_fit() {
        let mut s = Session::new();
        s.new_workbook();
        s.execute("range.setValues", json!({"range": "A1", "values": [["Kota", 5]]})).expect("values");
        assert!(form(&mut s, 9, (300, 300)).is_ok(), "a page past the last shows the last");
    }
}
