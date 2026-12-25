//! Page setup, view settings and document properties of an .ods file.

use std::collections::HashMap;

use craft_odf::style::Styles;
use craft_odf::units::{length_pt, percent};
use craft_xml::{El, Node};
use gridcraft_core::{CellRef, MAX_COLS, MAX_ROWS};
use gridcraft_model::{CalcMode, Orientation, PageOrder, Sheet, Visibility, Workbook, paper};

use super::{formula, layout};

/// The page setup of the sheet's master page.
pub(super) fn read(sheet: &mut Sheet, styles: &Styles, t: &layout::Table) {
    let p = &mut sheet.print;
    p.excluded = t.attr("table:print") == Some("false");
    // Several areas are separated by spaces, which a quoted sheet name may hold too.
    let areas = t.attr("table:print-ranges").unwrap_or_default();
    p.print_area = formula::read_reference(first_address(areas), &str::to_string).map(|r| r.range());
    let master = t.attr("table:style-name").into_iter().flat_map(|n| styles.chain("table", n)).find_map(|s| s.master_page.clone());
    let Some(master) = styles.master_page(master.as_deref().unwrap_or("Default")) else { return };

    // A header says nothing when it is turned off or empty.
    let code = |tag: &str| master.child(tag).filter(|h| h.attr("style:display") != Some("false")).map(header_code);
    p.header = code("style:header").unwrap_or_default();
    p.footer = code("style:footer").unwrap_or_default();
    let (even, first) = ((code("style:header-left"), code("style:footer-left")), (code("style:header-first"), code("style:footer-first")));
    p.different_odd_even = even.0.is_some() || even.1.is_some();
    p.different_first = first.0.is_some() || first.1.is_some();
    (p.even_header, p.even_footer) = (even.0.unwrap_or_default(), even.1.unwrap_or_default());
    (p.first_header, p.first_footer) = (first.0.unwrap_or_default(), first.1.unwrap_or_default());

    let Some(layout) = master.attr("style:page-layout-name").and_then(|n| styles.page_layout(n)) else { return };
    let Some(page) = &layout.page else { return };
    let length = |e: &El, a: &str| e.attr(a).and_then(length_pt);
    if page.attr("style:print-orientation") == Some("landscape") {
        p.orientation = Orientation::Landscape;
    }
    if let (Some(w), Some(h)) = (length(page, "fo:page-width"), length(page, "fo:page-height"))
        && let Some(name) = paper::for_size(w.min(h) as f32, w.max(h) as f32)
    {
        p.paper = name.to_string();
    }
    let all = length(page, "fo:margin");
    let margin = |side: &str| length(page, &format!("fo:margin-{side}")).or(all).map(|v| (v / 72.0 * 1000.0).round() as f32 / 1000.0);
    let [left, right, top, bottom, header, footer] = &mut p.margins;
    for (slot, side) in [(left, "left"), (right, "right")] {
        *slot = margin(side).unwrap_or(*slot);
    }
    // With a header, the page's margin is the header's and the text starts below it.
    for (slot, own, side, area, text) in [
        (top, header, "top", &layout.header, [&p.header, &p.even_header, &p.first_header]),
        (bottom, footer, "bottom", &layout.footer, [&p.footer, &p.even_footer, &p.first_footer]),
    ] {
        let Some(edge) = margin(side) else { continue };
        *slot = edge;
        if text.iter().any(|t| !t.is_empty()) {
            *own = edge;
            let height = area.as_ref().and_then(|a| length(a, "fo:min-height").or_else(|| length(a, "svg:height"))).unwrap_or(0.0);
            *slot = ((f64::from(edge) + height / 72.0) * 1000.0).round() as f32 / 1000.0;
        }
    }
    let pages = |a: &str| page.attr(a).and_then(|n| n.parse::<u16>().ok());
    if let Some(s) = page.attr("style:scale-to").and_then(percent) {
        p.scale = (s * 100.0).round().clamp(10.0, 400.0) as u16;
    }
    let fit = (pages("style:scale-to-X"), pages("style:scale-to-Y"));
    if fit.0.is_some() || fit.1.is_some() {
        p.fit_to = Some((fit.0.unwrap_or(0), fit.1.unwrap_or(0)));
    }
    let print = page.attr("style:print").unwrap_or_default();
    p.gridlines = print.split_whitespace().any(|w| w == "grid");
    p.headings = print.split_whitespace().any(|w| w == "headers");
    let centered = page.attr("style:table-centering").unwrap_or_default();
    p.center_h = matches!(centered, "horizontal" | "both");
    p.center_v = matches!(centered, "vertical" | "both");
    if page.attr("style:print-page-order") == Some("ltr") {
        p.page_order = PageOrder::OverThenDown;
    }
    p.first_page_number = page.attr("style:first-page-number").and_then(|n| n.parse().ok()).filter(|n| *n > 0);
}

fn first_address(list: &str) -> &str {
    let mut in_quotes = false;
    let end = list.char_indices().find(|(_, c)| {
        in_quotes ^= *c == '\'';
        *c == ' ' && !in_quotes
    });
    end.and_then(|(i, _)| list.get(..i)).unwrap_or(list)
}

/// A header or footer as Excel's code (`&LReport&RPage &P`). Its text formats are left out.
fn header_code(e: &El) -> String {
    let mut out = String::new();
    let region = |tag: &str| e.child(tag).map(header_text).unwrap_or_default();
    for (tag, mark) in [("style:region-left", "&L"), ("style:region-center", "&C"), ("style:region-right", "&R")] {
        let text = region(tag);
        if !text.is_empty() {
            out.push_str(mark);
            out.push_str(&text);
        }
    }
    // Text outside any region is centred.
    if out.is_empty() && !header_text(e).is_empty() && e.child("text:p").is_some() {
        out = format!("&C{}", header_text(e));
    }
    out
}

fn header_text(e: &El) -> String {
    let lines: Vec<String> = e
        .children("text:p")
        .map(|p| {
            let mut s = String::new();
            header_line(p, &mut s);
            s
        })
        .collect();
    lines.join("\n")
}

fn header_line(e: &El, out: &mut String) {
    for n in &e.children {
        match n {
            Node::Text(t) | Node::CData(t) => out.push_str(&t.replace('&', "&&")),
            Node::El(e) => match e.name.as_str() {
                "text:page-number" => out.push_str("&P"),
                "text:page-count" => out.push_str("&N"),
                "text:date" => out.push_str("&D"),
                "text:time" => out.push_str("&T"),
                "text:sheet-name" => out.push_str("&A"),
                "text:file-name" | "text:title" => out.push_str("&F"),
                "text:s" => out.push(' '),
                _ => header_line(e, out),
            },
            _ => {}
        }
    }
}

/// `settings.xml`: how each sheet is shown, and which is in front.
pub(super) fn settings(wb: &mut Workbook, settings: Option<&El>, names: &HashMap<String, String>) {
    let visible = |wb: &Workbook, i: usize| wb.sheet(i).is_some_and(|s| s.visibility == Visibility::Visible);
    // A workbook needs a sheet to show.
    if !(0..wb.sheets.len()).any(|i| visible(wb, i))
        && let Some(s) = wb.sheet_mut(0)
    {
        s.visibility = Visibility::Visible;
    }
    let first = (0..wb.sheets.len()).find(|i| visible(wb, *i)).unwrap_or(0);
    wb.set_active_sheet(first);
    let Some(root) = settings else { return };
    let named = |e: &El, n: &str| e.attr("config:name") == Some(n);
    fn value(e: &El, name: &str) -> Option<String> {
        e.children("config:config-item").find(|i| i.attr("config:name") == Some(name)).map(El::deep_text)
    }
    if root.find_all("config:config-item").any(|i| named(i, "AutoCalculate") && i.deep_text() == "false") {
        wb.calc.mode = CalcMode::Manual;
    }
    let Some(view) =
        root.find_all("config:config-item-map-indexed").find(|m| named(m, "Views")).and_then(|m| m.child("config:config-item-map-entry"))
    else {
        return;
    };
    let on = |name: &str| value(view, name).is_none_or(|v| v != "false");
    let (headings, zeros, grid) = (on("HasColumnRowHeaders"), on("ShowZeroValues"), on("ShowGrid"));
    let entries: HashMap<String, &El> = view
        .children("config:config-item-map-named")
        .filter(|m| named(m, "Tables"))
        .flat_map(|m| m.children("config:config-item-map-entry"))
        .filter_map(|e| {
            let name = e.attr("config:name")?;
            Some((names.get(name).cloned().unwrap_or_else(|| name.to_string()), e))
        })
        .collect();
    for i in 0..wb.sheets.len() {
        let Some(sheet) = wb.sheet_mut(i) else { continue };
        (sheet.show_headings, sheet.show_zeros, sheet.show_gridlines) = (headings, zeros, grid);
        let Some(e) = entries.get(&sheet.name) else { continue };
        let number = |name: &str, limit: u32| value(e, name).and_then(|v| v.parse::<u32>().ok()).filter(|v| *v < limit).unwrap_or(0);
        let frozen = |mode: &str, position: &str, limit: u32| if number(mode, 3) == 2 { number(position, limit) } else { 0 };
        let rows = frozen("VerticalSplitMode", "VerticalSplitPosition", MAX_ROWS);
        let cols = frozen("HorizontalSplitMode", "HorizontalSplitPosition", MAX_COLS);
        if rows > 0 || cols > 0 {
            sheet.set_frozen_panes(Some((rows, cols)));
        }
        sheet.view_active = CellRef::new(number("CursorPositionY", MAX_ROWS), number("CursorPositionX", MAX_COLS));
        sheet.view_top_left = CellRef::new(
            if rows > 0 {
                number("PositionBottom", MAX_ROWS).max(rows)
            } else {
                number("PositionBottom", MAX_ROWS).max(number("PositionTop", MAX_ROWS))
            },
            if cols > 0 { number("PositionRight", MAX_COLS).max(cols) } else { number("PositionLeft", MAX_COLS) },
        );
        if let Some(z) = value(e, "ZoomValue").and_then(|z| z.parse::<u16>().ok()).filter(|z| (10..=400).contains(z)) {
            sheet.zoom = z;
        }
        if let Some(g) = value(e, "ShowGrid") {
            sheet.show_gridlines = g != "false";
        }
    }
    let active = value(view, "ActiveTable").map(|n| names.get(&n).cloned().unwrap_or(n)).and_then(|n| wb.sheet_index(&n));
    if let Some(i) = active.filter(|i| visible(wb, *i)) {
        wb.set_active_sheet(i);
    }
}

pub(super) fn meta(wb: &mut Workbook, meta: Option<&El>) {
    let Some(m) = meta.and_then(|r| r.child("office:meta")) else { return };
    let text = |tag: &str| m.child(tag).map(El::deep_text).unwrap_or_default();
    let p = &mut wb.props;
    p.title = text("dc:title");
    p.subject = text("dc:subject");
    p.description = text("dc:description");
    p.author = text("meta:initial-creator");
    if p.author.is_empty() {
        p.author = text("dc:creator");
    }
    p.keywords = m.children("meta:keyword").map(El::deep_text).collect::<Vec<_>>().join(", ");
    p.company = m.children("meta:user-defined").find(|u| u.attr("meta:name") == Some("Company")).map(El::deep_text).unwrap_or_default();
}
