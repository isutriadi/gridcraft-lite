//! A number format code (`#,##0.00;[Red]-#,##0.00`) as OpenDocument data styles (ODF 1.3 Part 3,
//! §16.29). Reading them back is `craft_odf::number`'s.

use std::fmt::Write as _;

use craft_xml::{esc, esc_attr};

/// What a format shows a number as, which decides how the cell's value is written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Number,
    Percentage,
    Currency,
    /// A calendar date, with or without a time.
    Date,
    /// A time of day or a duration.
    Time,
    Text,
}

#[derive(Clone, Debug, PartialEq)]
enum Part {
    General,
    /// The digits and separators of a number, `0`, `#`, `?`, `.` and `,`, with the texts among them.
    Digits(Vec<Digit>),
    Exponent {
        digits: usize,
        plus: bool,
    },
    Slash,
    Text(String),
    /// `_x`: a space as wide as `x`.
    Blank(char),
    Fill(char),
    Currency(String),
    Percent,
    /// `@`.
    Content,
    /// A run of `y`, `m`, `d`, `h`, `s`, `e` or `g`, and whether it was in brackets (`[h]`).
    Date {
        letter: char,
        count: usize,
        elapsed: bool,
    },
    /// The decimals of seconds.
    Fraction(usize),
    AmPm,
}

#[derive(Clone, Debug, PartialEq)]
enum Digit {
    Place(char),
    Point,
    Comma,
    Text(String),
}

#[derive(Clone, Debug, Default)]
struct Section {
    color: Option<&'static str>,
    condition: Option<String>,
    parts: Vec<Part>,
}

const COLORS: [(&str, &str); 8] = [
    ("red", "#ff0000"),
    ("blue", "#0000ff"),
    ("green", "#00ff00"),
    ("black", "#000000"),
    ("white", "#ffffff"),
    ("yellow", "#ffff00"),
    ("magenta", "#ff00ff"),
    ("cyan", "#00ffff"),
];

fn is_symbol(c: char) -> bool {
    matches!(c, '$' | '€' | '£' | '¥' | '₹' | '₩' | '₽' | '₪' | '₫' | '฿')
}

impl Section {
    fn kind(&self) -> Kind {
        let has = |f: &dyn Fn(&Part) -> bool| self.parts.iter().any(f);
        if has(&|p| matches!(p, Part::Date { letter: 'y' | 'd' | 'M' | 'e' | 'g', .. })) {
            Kind::Date
        } else if has(&|p| matches!(p, Part::Date { .. } | Part::AmPm)) {
            Kind::Time
        } else if has(&|p| matches!(p, Part::Percent)) {
            Kind::Percentage
        } else if has(&|p| matches!(p, Part::Currency(_))) {
            Kind::Currency
        } else if has(&|p| matches!(p, Part::Content)) {
            Kind::Text
        } else {
            Kind::Number
        }
    }

    fn text(&mut self, t: &str) {
        match self.parts.last_mut() {
            Some(Part::Text(s)) => s.push_str(t),
            _ => self.parts.push(Part::Text(t.to_string())),
        }
    }

    fn digit(&mut self, d: Digit) {
        match self.parts.last_mut() {
            Some(Part::Digits(run)) => run.push(d),
            _ => self.parts.push(Part::Digits(vec![d])),
        }
    }

    /// What `[…]` says: a colour, a condition, an elapsed time, or a currency and its locale.
    fn bracket(&mut self, body: &str) {
        let lower = body.to_ascii_lowercase();
        if let Some((_, rgb)) = COLORS.iter().find(|(n, _)| *n == lower) {
            self.color = Some(rgb);
        } else if let Some(rest) = body.strip_prefix('$') {
            let symbol = rest.split('-').next().unwrap_or_default();
            if !symbol.is_empty() {
                self.parts.push(Part::Currency(symbol.to_string()));
            }
        } else if lower.starts_with(['<', '>', '=']) {
            let number = lower.trim_start_matches(['<', '>', '=']).trim();
            if number.parse::<f64>().is_ok_and(f64::is_finite) {
                let op = lower.get(..lower.len() - lower.trim_start_matches(['<', '>', '=']).len()).unwrap_or("=");
                self.condition = Some(format!("{}{number}", if op == "<>" { "!=" } else { op }));
            }
        } else if let Some(c) = lower.chars().next().filter(|c| matches!(c, 'h' | 'm' | 's') && lower.chars().all(|x| x == *c)) {
            self.parts.push(Part::Date { letter: c, count: lower.len(), elapsed: true });
        }
    }
}

fn sections(code: &str) -> Vec<Section> {
    let mut out = vec![Section::default()];
    let mut rest = code;
    while let Some(c) = rest.chars().next() {
        let Some(sec) = out.last_mut() else { break };
        let after = rest.get(c.len_utf8()..).unwrap_or_default();
        let next = after.chars().next();
        let run = rest.len() - rest.trim_start_matches([c.to_ascii_lowercase(), c.to_ascii_uppercase()]).len();
        let starts = |p: &str| rest.get(..p.len()).is_some_and(|s| s.eq_ignore_ascii_case(p));
        let len = match c {
            ';' => {
                out.push(Section::default());
                1
            }
            '"' => {
                let text = after.split('"').next().unwrap_or_default();
                sec.text(text);
                (text.len() + 2).min(rest.len())
            }
            '\\' | '_' | '*' => {
                if let Some(n) = next {
                    match c {
                        '_' => sec.parts.push(Part::Blank(n)),
                        '*' => sec.parts.push(Part::Fill(n)),
                        _ => sec.text(n.encode_utf8(&mut [0; 4])),
                    }
                }
                1 + next.map_or(0, char::len_utf8)
            }
            '[' if after.contains(']') => {
                let body = after.split(']').next().unwrap_or_default();
                sec.bracket(body);
                body.len() + 2
            }
            '0' | '#' | '?' => {
                sec.digit(Digit::Place(c));
                1
            }
            ',' if matches!(sec.parts.last(), Some(Part::Digits(_))) => {
                sec.digit(Digit::Comma);
                1
            }
            '.' if matches!(sec.parts.last(), Some(Part::Date { letter: 's', .. })) && next == Some('0') => {
                let n = after.len() - after.trim_start_matches('0').len();
                sec.parts.push(Part::Fraction(n));
                1 + n
            }
            '.' if matches!(sec.parts.last(), Some(Part::Digits(_))) || matches!(next, Some('0' | '#' | '?')) => {
                sec.digit(Digit::Point);
                1
            }
            '%' => {
                sec.parts.push(Part::Percent);
                1
            }
            '@' => {
                sec.parts.push(Part::Content);
                1
            }
            '/' if matches!(sec.parts.last(), Some(Part::Digits(_))) => {
                sec.parts.push(Part::Slash);
                let fixed = after.len() - after.trim_start_matches(|c: char| c.is_ascii_digit()).len();
                if fixed > 0 && !after.starts_with('0') {
                    sec.text(after.get(..fixed).unwrap_or_default());
                    1 + fixed
                } else {
                    1
                }
            }
            'e' | 'E' if matches!(next, Some('+' | '-')) => {
                let zeros = after.get(1..).unwrap_or_default();
                let digits = zeros.len() - zeros.trim_start_matches('0').len();
                sec.parts.push(Part::Exponent { digits, plus: next == Some('+') });
                2 + digits
            }
            _ if starts("general") => {
                sec.parts.push(Part::General);
                7
            }
            _ if starts("am/pm") => {
                sec.parts.push(Part::AmPm);
                5
            }
            _ if starts("a/p") => {
                sec.parts.push(Part::AmPm);
                3
            }
            'y' | 'Y' | 'm' | 'M' | 'd' | 'D' | 'h' | 'H' | 's' | 'S' | 'e' | 'E' | 'g' | 'G' => {
                sec.parts.push(Part::Date { letter: c.to_ascii_lowercase(), count: run, elapsed: false });
                run
            }
            c if is_symbol(c) => {
                sec.parts.push(Part::Currency(c.to_string()));
                1
            }
            c => {
                sec.text(c.encode_utf8(&mut [0; 4]));
                c.len_utf8()
            }
        };
        rest = rest.get(len.max(1)..).unwrap_or_default();
    }
    for s in &mut out {
        months(&mut s.parts);
        s.parts = embedded(std::mem::take(&mut s.parts));
    }
    out
}

/// `m` is minutes next to hours or seconds, else the month (`M` here).
fn months(parts: &mut [Part]) {
    let letters: Vec<(usize, char)> =
        parts.iter().enumerate().filter_map(|(i, p)| if let Part::Date { letter, .. } = p { Some((i, *letter)) } else { None }).collect();
    for (k, (i, letter)) in letters.iter().enumerate() {
        let near = |d: usize| letters.get(d).map(|(_, l)| *l);
        let minutes = k.checked_sub(1).and_then(near) == Some('h') || near(k + 1) == Some('s');
        if *letter == 'm'
            && !minutes
            && let Some(Part::Date { letter, elapsed: false, .. }) = parts.get_mut(*i)
        {
            *letter = 'M';
        }
    }
}

/// Text between the digits of one number (`000-00-0000`) belongs to the number. After a point,
/// or next to a fraction or an exponent, it doesn't.
fn embedded(parts: Vec<Part>) -> Vec<Part> {
    let numbers = parts.iter().filter(|p| matches!(p, Part::Digits(_))).count();
    let plain = !parts.iter().any(|p| matches!(p, Part::Slash | Part::Exponent { .. }) || matches!(p, Part::Digits(d) if d.contains(&Digit::Point)));
    if numbers < 2 || !plain {
        return parts;
    }
    let mut out: Vec<Part> = Vec::new();
    let mut left = numbers;
    for p in parts {
        let inside = left > 0 && left < numbers;
        match (p, out.last_mut()) {
            (Part::Digits(d), Some(Part::Digits(run))) if inside => {
                run.extend(d);
                left -= 1;
            }
            (Part::Digits(d), _) => {
                out.push(Part::Digits(d));
                left -= 1;
            }
            (Part::Text(t), Some(Part::Digits(run))) if inside => run.push(Digit::Text(t)),
            (p, _) => out.push(p),
        }
    }
    out
}

/// Attributes and embedded texts of a number's digits.
#[derive(Default)]
struct Number {
    min: usize,
    blank: usize,
    decimals: usize,
    min_decimals: usize,
    grouping: bool,
    thousands: usize,
    texts: Vec<(usize, String)>,
}

fn number(digits: &[Digit]) -> Number {
    let point = digits.iter().position(|d| *d == Digit::Point).unwrap_or(digits.len());
    let (int, frac) = digits.split_at(point);
    let places = |ds: &[Digit], f: &dyn Fn(char) -> bool| ds.iter().filter(|d| matches!(d, Digit::Place(c) if f(*c))).count();
    let trailing = digits.iter().rev().take_while(|d| **d == Digit::Comma).count();
    let first = int.iter().position(|d| matches!(d, Digit::Place('0' | '?'))).unwrap_or(int.len());
    let mut n = Number {
        min: places(int.get(first..).unwrap_or_default(), &|_| true),
        blank: places(int, &|c| c == '?'),
        decimals: places(frac, &|_| true),
        min_decimals: places(frac, &|c| c != '#'),
        // A comma with a digit on both sides groups thousands; trailing ones scale.
        grouping: int.iter().enumerate().any(|(i, d)| *d == Digit::Comma && int.iter().skip(i).any(|d| matches!(d, Digit::Place(_)))),
        thousands: trailing,
        texts: Vec::new(),
    };
    for (i, d) in int.iter().enumerate() {
        if let Digit::Text(t) = d {
            n.texts.push((places(int.get(i..).unwrap_or_default(), &|_| true), t.clone()));
        }
    }
    n
}

impl Number {
    fn attributes(&self) -> String {
        let mut a = format!(
            " number:decimal-places=\"{}\" number:min-decimal-places=\"{}\" number:min-integer-digits=\"{}\"",
            self.decimals, self.min_decimals, self.min
        );
        if self.blank > 0 {
            let _ = write!(a, " loext:max-blank-integer-digits=\"{}\"", self.blank);
        }
        if self.grouping {
            a.push_str(" number:grouping=\"true\"");
        }
        a
    }

    fn write(&self, out: &mut String) {
        let _ = write!(out, "<number:number{}", self.attributes());
        if self.thousands > 0 {
            let _ = write!(out, " number:display-factor=\"1{}\"", "000".repeat(self.thousands.min(6)));
        }
        if self.texts.is_empty() {
            out.push_str("/>");
            return;
        }
        out.push('>');
        for (position, text) in &self.texts {
            let _ = write!(out, "<number:embedded-text number:position=\"{position}\">{}</number:embedded-text>", esc(text));
        }
        out.push_str("</number:number>");
    }
}

fn write_text(out: &mut String, text: &str) {
    let _ = write!(out, "<number:text>{}</number:text>", esc(text));
}

fn write_date(out: &mut String, letter: char, count: usize, decimals: usize) {
    let long = |on: bool| if on { " number:style=\"long\"" } else { "" };
    let _ = match (letter, count) {
        ('y' | 'e', n) => write!(out, "<number:year{}/>", long(n > 2 || letter == 'e')),
        ('M', n) if n > 2 => write!(out, "<number:month number:textual=\"true\"{}/>", long(n == 4)),
        ('M', n) => write!(out, "<number:month{}/>", long(n == 2)),
        ('d', n) if n > 2 => write!(out, "<number:day-of-week{}/>", long(n > 3)),
        ('d', n) => write!(out, "<number:day{}/>", long(n == 2)),
        ('g', n) => write!(out, "<number:era{}/>", long(n > 2)),
        ('h', n) => write!(out, "<number:hours{}/>", long(n > 1)),
        ('m', n) => write!(out, "<number:minutes{}/>", long(n > 1)),
        (_, n) if decimals > 0 => write!(out, "<number:seconds{} number:decimal-places=\"{decimals}\"/>", long(n > 1)),
        (_, n) => write!(out, "<number:seconds{}/>", long(n > 1)),
    };
}

fn write_parts(out: &mut String, parts: &[Part]) {
    let mut i = 0;
    while let Some(part) = parts.get(i) {
        i += 1;
        match part {
            Part::General => out.push_str("<number:number number:min-integer-digits=\"1\"/>"),
            Part::Digits(d) => match (parts.get(i), parts.get(i + 1)) {
                (Some(Part::Exponent { digits, plus }), _) => {
                    let _ = write!(
                        out,
                        "<number:scientific-number{} number:min-exponent-digits=\"{digits}\" loext:forced-exponent-sign=\"{plus}\"/>",
                        number(d).attributes()
                    );
                    i += 1;
                }
                (Some(Part::Slash), Some(denominator)) => {
                    write_fraction(out, None, d, denominator);
                    i += 2;
                }
                // `# ?/?`: a whole number, a space and a fraction.
                (Some(Part::Text(space)), Some(Part::Digits(numerator))) if space == " " && parts.get(i + 2) == Some(&Part::Slash) => {
                    if let Some(denominator) = parts.get(i + 3) {
                        write_fraction(out, Some(d), numerator, denominator);
                    }
                    i += 4;
                }
                _ => number(d).write(out),
            },
            Part::Exponent { .. } | Part::Fraction(_) => {}
            Part::Slash => write_text(out, "/"),
            Part::Text(t) => write_text(out, t),
            Part::Blank(c) => {
                let _ = write!(out, "<number:text loext:blank-width-char=\"{}\"> </number:text>", esc_attr(&c.to_string()));
            }
            Part::Fill(c) => {
                let _ = write!(out, "<number:fill-character>{}</number:fill-character>", esc(&c.to_string()));
            }
            Part::Currency(s) => {
                let _ = write!(out, "<number:currency-symbol>{}</number:currency-symbol>", esc(s));
            }
            Part::Percent => write_text(out, "%"),
            Part::Content => out.push_str("<number:text-content/>"),
            Part::Date { letter, count, .. } => {
                let decimals = if let Some(Part::Fraction(n)) = parts.get(i) { *n } else { 0 };
                write_date(out, *letter, *count, decimals);
            }
            Part::AmPm => out.push_str("<number:am-pm/>"),
        }
    }
}

fn write_fraction(out: &mut String, int: Option<&[Digit]>, numerator: &[Digit], denominator: &Part) {
    out.push_str("<number:fraction");
    if let Some(int) = int {
        let _ = write!(out, " number:min-integer-digits=\"{}\"", number(int).min);
    }
    let _ = write!(out, " number:min-numerator-digits=\"{}\"", numerator.len());
    let _ = match denominator {
        Part::Text(fixed) => write!(out, " number:denominator-value=\"{fixed}\"/>"),
        Part::Digits(d) => write!(out, " number:min-denominator-digits=\"{}\"/>", d.len()),
        _ => write!(out, " number:min-denominator-digits=\"1\"/>"),
    };
}

fn element(kind: Kind) -> &'static str {
    match kind {
        Kind::Number => "number:number-style",
        Kind::Percentage => "number:percentage-style",
        Kind::Currency => "number:currency-style",
        Kind::Date => "number:date-style",
        Kind::Time => "number:time-style",
        Kind::Text => "number:text-style",
    }
}

fn write_section(out: &mut String, name: &str, s: &Section, maps: &[(String, String)]) {
    let tag = element(s.kind());
    let _ = write!(out, "<{tag} style:name=\"{name}\"");
    if !maps.is_empty() || name.contains('P') {
        out.push_str(" style:volatile=\"true\"");
    }
    if s.parts.iter().any(|p| matches!(p, Part::Date { elapsed: true, .. })) {
        out.push_str(" number:truncate-on-overflow=\"false\"");
    }
    out.push('>');
    if let Some(c) = s.color {
        let _ = write!(out, "<style:text-properties fo:color=\"{c}\"/>");
    }
    if s.parts.is_empty() {
        write_text(out, "");
    }
    write_parts(out, &s.parts);
    for (condition, apply) in maps {
        let _ = write!(out, "<style:map style:condition=\"value(){}\" style:apply-style-name=\"{apply}\"/>", esc_attr(condition));
    }
    let _ = write!(out, "</{tag}>");
}

/// Writes the data style `name` for `code`, and what it shows a number as. A code of several
/// sections becomes a style for each, chosen by conditions.
pub(super) fn write(out: &mut String, name: &str, code: &str) -> Kind {
    let all = sections(code);
    let is_text = |s: &Section| s.kind() == Kind::Text;
    let numbers = if all.len() > 3 { 3 } else { all.len() - usize::from(all.len() > 1 && all.last().is_some_and(is_text)) };
    let (numeric, text) = all.split_at(numbers);
    // The conditions a code leaves out: positive, negative, zero.
    let explicit = numeric.iter().any(|s| s.condition.is_some());
    let default = |i: usize| match (numbers, i) {
        (2, 0) => ">=0",
        (_, 0) => ">0",
        _ => "<0",
    };
    let mut maps = Vec::new();
    // The last section is the style itself; with a text section, which only shows text, that is
    // the text's and every number has a condition.
    let (base, conditional) = match (text.first(), numeric.split_last()) {
        (Some(t), _) => (t, numeric),
        (None, Some((last, others))) => (last, others),
        (None, None) => return Kind::Number,
    };
    for (i, s) in conditional.iter().enumerate() {
        let last = i + 1 == numbers;
        let condition = match &s.condition {
            Some(c) => c.clone(),
            None if last => "<=1.7976931348623157E+308".to_string(),
            None if explicit && i > 0 => "<0".to_string(),
            None => default(i).to_string(),
        };
        let part = format!("{name}P{i}");
        write_section(out, &part, s, &[]);
        maps.push((condition, part));
    }
    write_section(out, name, base, &maps);
    numeric.first().map_or(Kind::Text, Section::kind)
}

/// A code read from a file, without the conditions a code of three or four sections has anyway
/// and the quotes of a section that shows nothing.
pub(super) fn tidy(code: &str) -> String {
    // How LibreOffice's own format for TRUE and FALSE reads.
    if code == "\"TRUE\";\"TRUE\";\"FALSE\"" {
        return "General".into();
    }
    let code = code.replace(";\"\";", ";;");
    let Some(rest) = code.strip_prefix("[>0]") else { return code };
    match rest.find(";[<0]") {
        Some(i) if rest.get(..i).is_some_and(|s| s.matches('"').count() % 2 == 0) => rest.replacen(";[<0]", ";", 1),
        _ => code,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read_back(code: &str) -> (Kind, Option<String>) {
        let mut xml = String::from("<office:styles>");
        let kind = write(&mut xml, "N1", code);
        xml.push_str("</office:styles>");
        let el = craft_xml::parse(xml.as_bytes()).unwrap();
        let mut styles = craft_odf::number::DataStyles::default();
        styles.add(&el);
        (kind, styles.format_code("N1").map(|c| tidy(&c)))
    }

    #[test]
    fn codes_survive_data_styles() {
        for (code, kind) in [
            ("0", Kind::Number),
            ("0.00", Kind::Number),
            ("#,##0", Kind::Number),
            ("#,##0.00;[Red]-#,##0.00", Kind::Number),
            ("0.0#", Kind::Number),
            ("0%", Kind::Percentage),
            ("0.00%", Kind::Percentage),
            ("0.00E+00", Kind::Number),
            ("# ?/?", Kind::Number),
            ("# ??/16", Kind::Number),
            ("$#,##0.00", Kind::Currency),
            ("[$Rp]#,##0", Kind::Currency),
            ("_($* #,##0.00_);_($* (#,##0.00);_($* -??_);_(@_)", Kind::Currency),
            ("dd/mm/yyyy", Kind::Date),
            ("d mmmm yyyy", Kind::Date),
            ("ddd, mmm yy", Kind::Date),
            ("yyyy-mm-dd hh:mm:ss.000", Kind::Date),
            ("h:mm AM/PM", Kind::Time),
            ("[h]:mm:ss", Kind::Time),
            ("mm:ss.0", Kind::Time),
            ("@", Kind::Text),
            ("000-00-0000", Kind::Number),
            ("#,##0.0,,\"M\"", Kind::Number),
            ("0.00\" kg\"", Kind::Number),
            ("[<100]0.00;[>=1000]#,##0;0", Kind::Number),
            ("0;-0;;@", Kind::Number),
        ] {
            assert_eq!(read_back(code), (kind, Some(code.to_string())), "{code}");
        }
    }

    #[test]
    fn odd_codes_do_not_break_the_xml() {
        for code in ["", ";;;", "[", "\"<&>", "\\", "_", "0/", "/", "e+", "[$-409]", "[h", "%%", "*", "0.0.0", "\u{20ac}0,", "?/0"] {
            read_back(code);
        }
    }
}
