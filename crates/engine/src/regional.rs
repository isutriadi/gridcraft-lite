//! Numbers and dates as the workbook's region writes them ([`Workbook::region`]): what a cell
//! shows, and what a person types. The engine's commands, formats and files stay in en-US form;
//! a front end turns typed text into that form with [`typed`] and shows a cell for editing with
//! [`edit_text`].

use gridcraft_core::parse::parse_input;
use gridcraft_core::region::{DateOrder, Region, default_region};
use gridcraft_core::{CellRef, Value};
use gridcraft_model::{Sheet, Workbook};
use gridcraft_numfmt::{Formatted, format_general_fit_in, format_value_in};

use crate::display;

/// Whether the workbook's region writes numbers and dates as en-US does.
fn is_default(region: &Region) -> bool {
    std::ptr::eq(region, default_region())
}

/// A value through a format code, written as the workbook's region writes it.
pub fn format(v: &Value, code: &str, wb: &Workbook) -> Formatted {
    format_value_in(v, code, wb.date_system, wb.region)
}

/// A General number shortened to `chars` characters, or `None` when it does not fit.
pub fn general_fit(n: f64, chars: usize, wb: &Workbook) -> Option<String> {
    format_general_fit_in(n, chars, wb.region)
}

/// Text typed into a cell, in the form the engine's commands read, and the number format it asks
/// for when it names the region's currency. Formulas are left alone: they have their own syntax.
pub fn typed(text: &str, wb: &Workbook) -> (String, Option<&'static str>) {
    let region = wb.region;
    let t = text.trim();
    if is_default(region) || t.is_empty() || t.starts_with(['\'', '=']) {
        return (text.to_owned(), None);
    }
    if let Some(n) = number(t, region) {
        return (n, None);
    }
    let bare = t.replacen(region.currency, "", 1);
    let bare = bare.strip_prefix('.').unwrap_or(&bare).trim();
    if t.contains(region.currency)
        && let Some(n) = number(bare, region)
    {
        let whole = !bare.contains(region.decimal);
        return (n.replace(',', ""), Some(if whole { region.currency_format_int } else { region.currency_format }));
    }
    if region.date_order == DateOrder::Dmy
        && let Some(d) = date(t, region)
        && matches!(parse_input(&d, wb.date_system).value, Value::Number(_))
    {
        return (d, None);
    }
    // A time, and a fraction after a whole number, are written alike everywhere.
    let same = t.contains(':') && !t.contains('/') || t.contains(' ') && t.contains('/') && !t.contains(':');
    if !same && matches!(parse_input(t, wb.date_system).value, Value::Number(_)) {
        // An en-US number or date that means nothing in this region.
        return (format!("'{text}"), None);
    }
    (text.to_owned(), None)
}

/// A number in the region's form, in en-US form. Groups must be whole.
fn number(t: &str, region: &Region) -> Option<String> {
    let body = t.trim_start_matches(['-', '+', '(']).trim_end_matches([')', '%', ' ']);
    let (body, power) = body.split_once(['e', 'E']).map_or((body, None), |(b, p)| (b, Some(p)));
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    if power.is_some_and(|p| !digits(p.trim_start_matches(['-', '+']))) {
        return None;
    }
    let (whole, part) = body.split_once(region.decimal).map_or((body, None), |(w, p)| (w, Some(p)));
    let mut groups = whole.split(|c| region.is_group(c));
    let first = groups.next().unwrap_or("");
    let rest: Vec<&str> = groups.collect();
    let fits = if rest.is_empty() {
        digits(first) || first.is_empty() && part.is_some_and(digits)
    } else {
        digits(first) && first.len() <= 3 && rest.iter().all(|g| digits(g) && g.len() == 3)
    };
    if !fits || part.is_some_and(|p| !p.is_empty() && !digits(p)) {
        return None;
    }
    Some(
        t.chars()
            .map(|c| {
                if c == region.decimal {
                    '.'
                } else if region.is_group(c) && c != ' ' {
                    ','
                } else {
                    c
                }
            })
            .collect(),
    )
}

/// A date with the day first, with or without a year and a time, in en-US form.
fn date(t: &str, region: &Region) -> Option<String> {
    let (day, time) = match t.rsplit_once(' ') {
        Some((d, time)) if time.contains(':') => (d.trim(), format!(" {time}")),
        _ => (t, String::new()),
    };
    let parts: Vec<&str> = day.split(['/', '-', ' ', region.date_sep]).filter(|p| !p.is_empty()).collect();
    let (d, m, year) = match parts.as_slice() {
        [d, m] => (*d, *m, String::new()),
        [d, m, y] => (*d, *m, format!("/{y}")),
        _ => return None,
    };
    let digits = |s: &str, max: usize| s.len() <= max && s.bytes().all(|b| b.is_ascii_digit());
    if !digits(d, 2) || !digits(year.trim_start_matches('/'), 4) {
        return None;
    }
    if digits(m, 2) {
        // `1 1/2` is a fraction.
        return (!day.contains(' ')).then(|| format!("{m}/{d}{year}{time}"));
    }
    let en = default_region().months_abbr.get(region.month_from_name(m)?.checked_sub(1)? as usize)?;
    Some(format!("{d}-{en}{}{time}", year.replace('/', "-")))
}

/// What the cell editor starts from, in the region's form: [`typed`] reads it back.
pub fn edit_text(wb: &Workbook, sheet: &Sheet, c: CellRef) -> String {
    let raw = display::edit_text(wb, sheet, c);
    let Some(cell) = sheet.cell(c).filter(|x| x.formula.is_none() && !is_default(wb.region)) else { return raw };
    match &cell.value {
        Value::Number(n) => {
            let code = wb.styles.get(cell.style).num_fmt.as_str();
            if !display::parsed(code).is_date() {
                return raw.replace('.', &wb.region.decimal.to_string());
            }
            let shown = match (*n < 1.0, n.fract() == 0.0) {
                (true, _) => "h:mm:ss".to_owned(),
                (_, true) => wb.region.short_date.to_owned(),
                _ => format!("{} h:mm:ss", wb.region.short_date),
            };
            format(&cell.value, &shown, wb).text
        }
        Value::Text(t) if !raw.starts_with('\'') && typed(t, wb).0 != **t => format!("'{raw}"),
        _ => raw,
    }
}

#[cfg(test)]
mod tests {
    use super::{edit_text, format, typed};
    use gridcraft_core::{CellRef, Value, region};
    use gridcraft_model::Workbook;

    fn indonesian() -> Workbook {
        let mut wb = Workbook::new();
        wb.region = region::lookup("id");
        wb
    }

    #[test]
    fn numbers_and_dates_show_as_the_region_writes_them() {
        let wb = indonesian();
        let show = |n: f64, code: &str| format(&Value::Number(n), code, &wb).text;
        assert_eq!(show(750.5, "General"), "750,5");
        assert_eq!(show(1_250_000.5, "#,##0.00"), "1.250.000,50");
        assert_eq!(show(1250.0, "\"Rp. \"#,##0"), "Rp. 1.250");
        assert_eq!(show(46381.0, "m/d/yyyy"), "25/12/2026");
        assert_eq!(show(46381.0, "dddd, d mmmm yyyy"), "Jumat, 25 Desember 2026");
        assert_eq!(show(46143.0, "d mmm"), "1 Mei");
        assert_eq!(format(&Value::text("1.5, a"), "General", &wb).text, "1.5, a");
        let filled = format(&Value::Number(1250.5), "\"Rp\"* #,##0.00", &wb);
        assert_eq!((filled.text.as_str(), filled.fill), ("Rp1.250,50", Some((' ', 2))));
    }

    #[test]
    fn typed_text_is_read_by_the_region() {
        let wb = indonesian();
        let read = |t: &str| typed(t, &wb).0;
        for (text, want) in [
            ("750,5", "750.5"),
            ("-1.250.000,75", "-1,250,000.75"),
            ("12,5%", "12.5%"),
            ("(1.000)", "(1,000)"),
            ("25/12/2026", "12/25/2026"),
            ("25-Des-2026", "25-Dec-2026"),
            ("17 Agustus 1945", "17-Aug-1945"),
            ("1/2/2026 10:30", "2/1/2026 10:30"),
            // Numbers and dates only en-US writes this way are text here.
            ("1.5", "'1.5"),
            ("12/25/2026", "'12/25/2026"),
            ("10:30", "10:30"),
            ("1 1/2", "1 1/2"),
            ("Solo, 12", "Solo, 12"),
            ("'0812", "'0812"),
            ("0812-345", "0812-345"),
        ] {
            assert_eq!(read(text), want, "{text}");
        }
        assert_eq!(typed("Rp 5.000", &wb), ("5000".into(), Some(wb.region.currency_format_int)));
        assert_eq!(typed("1.5", &Workbook::new()).0, "1.5");
    }

    #[test]
    fn what_the_editor_shows_reads_back_as_the_same_value() {
        let mut s = crate::Session::new();
        s.new_workbook();
        for (row, input) in ["1250.5", "12/25/2026", "12/25/2026 10:30", "10:30", "'750,5", "'1.5"].iter().enumerate() {
            s.execute("cell.set", serde_json::json!({"cell": CellRef::new(row as u32, 0).a1(), "input": input})).unwrap();
        }
        let mut wb = (*s.active().unwrap().wb).clone();
        wb.region = region::lookup("id");
        let sheet = wb.active().unwrap();
        for row in 0..6 {
            let text = edit_text(&wb, sheet, CellRef::new(row, 0));
            let back = gridcraft_core::parse::parse_input(&typed(&text, &wb).0, wb.date_system).value;
            assert_eq!(&back, &sheet.cell(CellRef::new(row, 0)).unwrap().value, "{text}");
        }
    }
}
