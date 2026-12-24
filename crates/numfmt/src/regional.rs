//! Numbers and dates written with a region's separators and names.

use gridcraft_core::region::{Region, default_region};
use gridcraft_core::{DateSystem, Value};

use crate::{Formatted, MAX_FORMAT_CODE_CHARS, NumberFormat, format_general_fit, format_value};

/// Stand-ins for a point and a comma that the format code gives as text, which no region changes.
const POINT: char = '\u{e000}';
const COMMA: char = '\u{e001}';

/// Whether a region writes numbers and dates as en-US does.
fn is_default(region: &Region) -> bool {
    std::ptr::eq(region, default_region())
}

/// A format code whose system date and time formats are the region's.
fn system_code<'a>(code: &'a str, region: &Region) -> &'a str {
    match code {
        "m/d/yyyy" => region.short_date,
        "m/d/yyyy h:mm" => region.datetime,
        "h:mm AM/PM" => region.short_time,
        "h:mm:ss AM/PM" => region.long_time,
        c if c.starts_with("[$-F800]") => region.long_date,
        c if c.starts_with("[$-F400]") => region.long_time,
        c => c,
    }
}

/// Replaces the points and commas a code gives as text (`"Rp. "`, `\.`) by their stand-ins.
fn guarded(code: &str) -> String {
    let (mut quoted, mut escaped) = (false, false);
    code.chars()
        .map(|c| {
            let literal = quoted || std::mem::take(&mut escaped);
            if c == '"' {
                quoted = !quoted;
            } else if !literal {
                escaped = c == '\\';
            }
            match c {
                '.' if literal => POINT,
                ',' if literal => COMMA,
                c => c,
            }
        })
        .collect()
}

/// A formatted number with the region's separators.
fn swap(text: &str, region: &Region) -> String {
    text.chars()
        .map(|c| match c {
            '.' => region.decimal,
            ',' => region.group,
            POINT => '.',
            COMMA => ',',
            c => c,
        })
        .collect()
}

/// A formatted date with the region's month and weekday names.
fn name(text: &str, region: &Region, full: bool) -> String {
    let en = default_region();
    let word = |w: &str| -> Option<&'static str> {
        let find = |from: &[&'static str], to: &[&'static str]| from.iter().position(|n| *n == w).and_then(|i| to.get(i).copied());
        let long = || find(&en.months, &region.months).or_else(|| find(&en.weekdays, &region.weekdays));
        let short = || find(&en.months_abbr, &region.months_abbr).or_else(|| find(&en.weekdays_abbr, &region.weekdays_abbr));
        // `May` is both.
        if full { long().or_else(short) } else { short().or_else(long) }
    };
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find(|c: char| c.is_ascii_alphabetic()) {
        let (before, tail) = rest.split_at(start);
        let (w, after) = tail.split_at(tail.find(|c: char| !c.is_ascii_alphabetic()).unwrap_or(tail.len()));
        out.push_str(before);
        out.push_str(word(w).unwrap_or(w));
        rest = after;
    }
    out.push_str(rest);
    out.replace(POINT, ".").replace(COMMA, ",")
}

/// [`format_value`] through the format `code`, written as `region` writes numbers and dates.
pub fn format_value_in(v: &Value, code: &str, sys: DateSystem, region: &Region) -> Formatted {
    // A code of more bytes than 4 × the character limit can't be within it: it shows as General
    // without being hashed or scanned again for every cell that shares it.
    if is_default(region) || !matches!(v, Value::Number(_)) || code.len() > 4 * MAX_FORMAT_CODE_CHARS {
        let code = if code.len() > 4 * MAX_FORMAT_CODE_CHARS { "General" } else { code };
        return format_value(v, &NumberFormat::parse_cached(code), sys);
    }
    let code = guarded(system_code(code, region));
    let parsed = NumberFormat::parse_cached(&code);
    let mut f = format_value(v, &parsed, sys);
    let date = parsed.is_date();
    let local = |t: &str| if date { name(t, region, code.contains("mmmm")) } else { swap(t, region) };
    let at = f.fill.map_or(0, |(_, at)| at);
    let (head, tail) = f.text.split_at_checked(at).unwrap_or(("", &f.text));
    let head = local(head);
    if let Some((_, at)) = &mut f.fill {
        *at = head.len();
    }
    f.text = head + &local(tail);
    f
}

/// A plain en-US number with the region's separators.
pub fn number_in(text: String, region: &Region) -> String {
    if is_default(region) { text } else { swap(&text, region) }
}

/// [`format_general_fit`] with the region's separators.
pub fn format_general_fit_in(n: f64, chars: usize, region: &Region) -> Option<String> {
    format_general_fit(n, chars).map(|t| number_in(t, region))
}
