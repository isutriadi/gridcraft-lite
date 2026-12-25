//! OpenFormula (ODF 1.3 Part 4) formula text to and from GridCraft's expression tree.
//!
//! OpenFormula puts references in brackets with a dot before the cell (`[$Data.$A$1:.B2]`),
//! separates arguments with `;` and an array's rows with `|`, and spells `~` and `!` for the
//! union and the intersection. What it has no words for (a spill reference, a table column) is
//! written in the `msoxl:` namespace, which OpenDocument allows for other formula languages and
//! office suites read: no formula is lost that way.

use std::borrow::Cow;
use std::cell::Cell;
use std::fmt::Write as _;

use gridcraft_core::{CellRef, col_to_letters, letters_to_col};
use gridcraft_formula::lexer::{Tok, Token};
use gridcraft_formula::{Anchor, BinOp, Dialect, Expr, RefKind, Reference, SheetSel, UnOp, is_external_workbook_qualifier, print_with};

use crate::tables::file_function_name;

/// Functions whose OpenFormula name is another word than GridCraft's.
const RENAMED: &[(&str, &str)] = &[
    ("SKEW.P", "SKEWP"),
    ("NORMSDIST", "LEGACY.NORMSDIST"),
    ("NORMSINV", "LEGACY.NORMSINV"),
    ("TDIST", "LEGACY.TDIST"),
    ("CHIDIST", "LEGACY.CHIDIST"),
    ("CHIINV", "LEGACY.CHIINV"),
    ("CHITEST", "LEGACY.CHITEST"),
    ("FDIST", "LEGACY.FDIST"),
    ("FINV", "LEGACY.FINV"),
    ("F.DIST", "FDIST"),
    ("F.INV", "FINV"),
    ("CHISQ.DIST", "CHISQDIST"),
    ("CHISQ.INV", "CHISQINV"),
];

/// Functions newer than Excel 2007 that OpenFormula itself defines; the others are written as
/// extensions, with the vendor's prefix.
const STANDARD: &[&str] = &[
    "ACOT",
    "ACOTH",
    "ARABIC",
    "BASE",
    "BINOM.DIST.RANGE",
    "BITAND",
    "BITLSHIFT",
    "BITOR",
    "BITRSHIFT",
    "BITXOR",
    "COMBINA",
    "COT",
    "COTH",
    "CSC",
    "CSCH",
    "DAYS",
    "DECIMAL",
    "GAMMA",
    "GAUSS",
    "IFNA",
    "IMCOSH",
    "IMCOT",
    "IMCSC",
    "IMCSCH",
    "IMSEC",
    "IMSECH",
    "IMSINH",
    "IMTAN",
    "ISOWEEKNUM",
    "MUNIT",
    "NUMBERVALUE",
    "PDURATION",
    "PERMUTATIONA",
    "PHI",
    "RRI",
    "SEC",
    "SECH",
    "UNICHAR",
    "UNICODE",
    "XOR",
];

/// Older functions whose arguments differ from OpenFormula's function of that name.
const EXTENSIONS: &[&str] = &["AGGREGATE", "CEILING", "FLOOR", "NETWORKDAYS.INTL", "WORKDAY.INTL"];

const VENDOR: &str = "COM.MICROSOFT.";

fn function_to_odf(name: &str) -> Cow<'_, str> {
    if let Some((_, odf)) = RENAMED.iter().find(|(n, _)| *n == name) {
        return Cow::Borrowed(odf);
    }
    let newer = file_function_name(name).is_some() && !STANDARD.contains(&name);
    if newer || EXTENSIONS.contains(&name) { Cow::Owned(format!("{VENDOR}{name}")) } else { Cow::Borrowed(name) }
}

fn function_from_odf(name: &str) -> String {
    let upper = name.to_ascii_uppercase();
    if let Some((excel, _)) = RENAMED.iter().find(|(_, odf)| *odf == upper) {
        return (*excel).to_string();
    }
    upper.strip_prefix(VENDOR).map_or(upper.clone(), str::to_string)
}

// ---------------------------------------------------------------------------------- writing

/// A sheet name as references spell it.
fn quoted_sheet(name: &str) -> String {
    let bare = name.chars().next().is_some_and(char::is_alphabetic) && name.chars().all(|c| c.is_alphanumeric() || c == '_');
    if bare { name.to_string() } else { format!("'{}'", name.replace('\'', "''")) }
}

fn anchor(a: &Anchor) -> String {
    let dollar = |abs: bool| if abs { "$" } else { "" };
    format!("{}{}{}{}", dollar(a.col_abs), col_to_letters(a.col), dollar(a.row_abs), u64::from(a.row) + 1)
}

/// A reference as OpenFormula spells it, without the brackets.
pub(super) fn reference(r: &Reference) -> String {
    let sheet = |n: &str| format!("${}", quoted_sheet(n));
    let (from, to) = match &r.sheet {
        SheetSel::Current => (String::new(), String::new()),
        SheetSel::Named(n) => (sheet(n), String::new()),
        SheetSel::Span(a, b) => (sheet(a), sheet(b)),
    };
    let dollar = |abs: bool| if abs { "$" } else { "" };
    let (first, last) = match &r.kind {
        RefKind::Cell(a) => (anchor(a), (!to.is_empty()).then(|| anchor(a))),
        RefKind::Range(a, b) => (anchor(a), Some(anchor(b))),
        RefKind::Rows(r0, a0, r1, a1) => (format!("{}{}", dollar(*a0), u64::from(*r0) + 1), Some(format!("{}{}", dollar(*a1), u64::from(*r1) + 1))),
        RefKind::Cols(c0, a0, c1, a1) => (format!("{}{}", dollar(*a0), col_to_letters(*c0)), Some(format!("{}{}", dollar(*a1), col_to_letters(*c1)))),
    };
    match last {
        Some(last) => format!("{from}.{first}:{to}.{last}"),
        None => format!("{from}.{first}"),
    }
}

/// OpenFormula's spelling. `foreign` is set when the formula has something it can't say.
struct OpenFormula<'a> {
    foreign: &'a Cell<bool>,
}

impl Dialect for OpenFormula<'_> {
    fn reference(&self, s: &mut String, r: &Reference, sep: &str) {
        let external = match &r.sheet {
            SheetSel::Current => false,
            SheetSel::Named(n) => is_external_workbook_qualifier(n) || n.contains(['[', ']']),
            SheetSel::Span(a, b) => a.contains(['[', ']']) || b.contains(['[', ']']),
        };
        if external || sep != ":" {
            self.foreign.set(true);
        }
        let _ = write!(s, "[{}]", reference(r));
    }
    fn name(&self, s: &mut String, n: &str) {
        // A name of one sheet, or of another workbook.
        if n.contains(['!', '[']) {
            self.foreign.set(true);
        }
        s.push_str(n);
    }
    fn struct_ref(&self, _: &mut String, _: &gridcraft_formula::StructRef) {
        self.foreign.set(true);
    }
    fn function<'a>(&self, name: &'a str) -> Cow<'a, str> {
        function_to_odf(name)
    }
    fn boolean(&self, b: bool) -> &'static str {
        if b { "TRUE()" } else { "FALSE()" }
    }
    fn separators(&self) -> (char, char, char) {
        (';', ';', '|')
    }
    fn operator(&self, op: BinOp) -> &'static str {
        match op {
            BinOp::Union => "~",
            BinOp::Intersect => "!",
            op => op.symbol(),
        }
    }
    fn unary_call(&self, op: UnOp) -> Option<&'static str> {
        if matches!(op, UnOp::At | UnOp::Spill | UnOp::Trim(_)) {
            self.foreign.set(true);
        }
        None
    }
}

/// The `table:formula` of a cell's formula `e`. `text` is how an .xlsx file spells the formula.
pub(super) fn write(e: &Expr, text: &str) -> String {
    open_formula(e).map_or_else(|| format!("msoxl:={text}"), |f| format!("of:={f}"))
}

/// `e` in OpenFormula, unless it has something that language can't say.
pub(super) fn open_formula(e: &Expr) -> Option<String> {
    let foreign = Cell::new(false);
    // A constant in an inline array is `TRUE`, not a call.
    e.walk(&mut |x| {
        if matches!(x, Expr::Invoke(..)) || matches!(x, Expr::Array(rows) if rows.iter().flatten().any(|v| matches!(v, Expr::Bool(_)))) {
            foreign.set(true);
        }
    });
    let text = print_with(e, &OpenFormula { foreign: &foreign });
    (!foreign.get()).then_some(text)
}

// ---------------------------------------------------------------------------------- reading

/// Reads a `table:formula` or a named expression's formula. `sheet` gives a sheet's name in the
/// workbook for its name in the file. `None` for a formula that can't be read.
pub(super) fn read(text: &str, sheet: &dyn Fn(&str) -> String) -> Option<Expr> {
    // The prefix is a namespace; without one the formula is OpenFormula by default.
    let (language, body) = match text.split_once(":=") {
        Some((p, body)) if p.chars().all(|c| c.is_ascii_alphanumeric()) => (p, body),
        _ => ("of", text.strip_prefix('=').unwrap_or(text)),
    };
    match language {
        "of" | "oooc" => gridcraft_formula::parse_tokens(tokens(body, sheet)?).ok(),
        "msoxl" => gridcraft_formula::parse(&crate::fmla::from_file(body)).ok(),
        _ => None,
    }
}

const OPERATORS: [(&str, &str); 13] = [
    ("<>", "<>"),
    ("<=", "<="),
    (">=", ">="),
    ("<", "<"),
    (">", ">"),
    ("=", "="),
    ("+", "+"),
    ("-", "-"),
    ("*", "*"),
    ("/", "/"),
    ("^", "^"),
    ("&", "&"),
    ("%", "%"),
];

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '.' | '\\' | '?')
}

fn tokens(src: &str, sheet: &dyn Fn(&str) -> String) -> Option<Vec<Token>> {
    let mut out: Vec<Token> = Vec::new();
    // What each open bracket is: a call `f`, a group `(` or an array `{`.
    let mut open: Vec<char> = Vec::new();
    let mut rest = src;
    while let Some(c) = rest.chars().next() {
        let start = src.len() - rest.len();
        let (tok, len) = match c {
            c if c.is_whitespace() => {
                rest = rest.trim_start();
                continue;
            }
            '"' => quoted(rest, '"').map(|(s, n)| (Tok::Text(s), n))?,
            '[' => {
                let end = bracket_end(rest)?;
                let body = rest.get(1..end)?;
                let tok = if body.contains("#REF!") { Tok::Error(gridcraft_core::CellError::Ref) } else { Tok::Ref(read_reference(body, sheet)?) };
                (tok, end + 1)
            }
            '(' => {
                open.push('(');
                (Tok::LParen, 1)
            }
            '{' => {
                open.push('{');
                (Tok::LBrace, 1)
            }
            ')' => {
                open.pop();
                (Tok::RParen, 1)
            }
            '}' => {
                open.pop();
                (Tok::RBrace, 1)
            }
            ';' => (Tok::Comma, 1),
            '|' if open.last() == Some(&'{') => (Tok::Semicolon, 1),
            // Excel's union needs parentheses of its own, which a call's are not.
            '~' if open.last() == Some(&'(') => (Tok::Comma, 1),
            '!' => (Tok::Space, 1),
            ':' => (Tok::Colon, 1),
            '#' => {
                let end = if rest.starts_with("#N/A") { 4 } else { rest.find(['!', '?'])? + 1 };
                (Tok::Error(gridcraft_core::CellError::parse(rest.get(..end)?)?), end)
            }
            c if c.is_ascii_digit() || c == '.' => number(rest)?,
            c if is_word(c) => {
                let end = rest.find(|c| !is_word(c)).unwrap_or(rest.len());
                let word = rest.get(..end)?;
                let after = rest.get(end..)?;
                if let Some(args) = after.trim_start().strip_prefix('(') {
                    let len = rest.len() - args.len();
                    let constant = args.trim_start().strip_prefix(')').and_then(|tail| match word.to_ascii_uppercase().as_str() {
                        "TRUE" => Some((Tok::Bool(true), rest.len() - tail.len())),
                        "FALSE" => Some((Tok::Bool(false), rest.len() - tail.len())),
                        _ => None,
                    });
                    constant.unwrap_or_else(|| {
                        open.push('f');
                        (Tok::Func(function_from_odf(word)), len)
                    })
                } else if CellRef::parse(word).is_some() {
                    // A cell is only named in brackets; what this would be is anyone's guess.
                    return None;
                } else {
                    (Tok::Word(word.to_string()), end)
                }
            }
            _ => {
                let (symbol, op) = OPERATORS.iter().find(|(s, _)| rest.starts_with(s))?;
                (Tok::Op(op), symbol.len())
            }
        };
        rest = rest.get(len..)?;
        out.push(Token { tok, start, end: start + len });
    }
    Some(out)
}

/// The text of the literal `s` starts with, its quotes undoubled, and its length in bytes.
fn quoted(s: &str, quote: char) -> Option<(String, usize)> {
    let mut text = String::new();
    let mut chars = s.char_indices().skip(1).peekable();
    while let Some((i, c)) = chars.next() {
        if c != quote {
            text.push(c);
        } else if chars.next_if(|(_, n)| *n == quote).is_some() {
            text.push(quote);
        } else {
            return Some((text, i + quote.len_utf8()));
        }
    }
    None
}

/// Where the `]` closing a reference is, past any quoted sheet name.
fn bracket_end(s: &str) -> Option<usize> {
    let mut in_quotes = false;
    s.char_indices().find_map(|(i, c)| {
        in_quotes ^= c == '\'';
        (c == ']' && !in_quotes).then_some(i)
    })
}

fn number(s: &str) -> Option<(Tok, usize)> {
    let digits = |s: &str| s.bytes().take_while(u8::is_ascii_digit).count();
    let mut end = digits(s);
    if s.get(end..)?.starts_with('.') {
        end += 1 + digits(s.get(end + 1..)?);
    }
    if let Some(exp) = s.get(end..)?.strip_prefix(['e', 'E']) {
        let sign = usize::from(exp.starts_with(['+', '-']));
        let n = digits(exp.get(sign..)?);
        if n > 0 {
            end += 1 + sign + n;
        }
    }
    s.get(..end)?.parse().ok().map(|n| (Tok::Number(n), end))
}

/// One end of a reference: a cell, a column or a row, each with whether it is absolute.
enum End {
    Cell(Anchor),
    Col(u32, bool),
    Row(u32, bool),
}

/// The sheet a side of a reference names, if any, and the end after its dot.
fn side(s: &str) -> Option<(Option<String>, &str)> {
    let named = s.strip_prefix('$').unwrap_or(s);
    if named.starts_with('\'') {
        let (name, len) = quoted(named, '\'')?;
        return Some((Some(name), named.get(len..)?.strip_prefix('.')?));
    }
    match s.rsplit_once('.') {
        Some(("", end)) => Some((None, end)),
        Some((_, end)) => Some((Some(named.rsplit_once('.')?.0.to_string()), end)),
        None => Some((None, s)),
    }
}

fn end_of(s: &str) -> Option<End> {
    let (col_abs, s) = s.strip_prefix('$').map_or((false, s), |r| (true, r));
    let letters = s.find(|c: char| !c.is_ascii_alphabetic()).unwrap_or(s.len());
    let (col, row) = s.split_at(letters);
    if col.is_empty() {
        return Some(End::Row(row.parse::<u32>().ok()?.checked_sub(1)?, col_abs));
    }
    let col = letters_to_col(col)?;
    if row.is_empty() {
        return Some(End::Col(col, col_abs));
    }
    let (row_abs, row) = row.strip_prefix('$').map_or((false, row), |r| (true, r));
    Some(End::Cell(Anchor { row: row.parse::<u32>().ok()?.checked_sub(1)?, col, row_abs, col_abs }))
}

/// Splits a range at its `:`, which a quoted sheet name may hold too.
fn split_range(s: &str) -> (&str, Option<&str>) {
    let mut in_quotes = false;
    let colon = s.char_indices().find(|(_, c)| {
        in_quotes ^= *c == '\'';
        *c == ':' && !in_quotes
    });
    match colon {
        Some((i, _)) => (s.get(..i).unwrap_or(s), s.get(i + 1..)),
        None => (s, None),
    }
}

/// A reference or a cell range address (`$Data.$A$1:.B2`), without brackets.
pub(super) fn read_reference(s: &str, sheet: &dyn Fn(&str) -> String) -> Option<Reference> {
    // `'file:///book.ods'#$Sheet.A1`: another workbook.
    if s.contains('#') && !s.contains('\'') || s.contains("'#") {
        return None;
    }
    let (first, last) = split_range(s);
    let (from, first) = side(first)?;
    let first = end_of(first)?;
    let (to, last) = match last {
        Some(l) => {
            let (to, l) = side(l)?;
            (to, Some(end_of(l)?))
        }
        None => (None, None),
    };
    let sel = match (from, to) {
        (Some(a), Some(b)) if a != b => SheetSel::Span(sheet(&a), sheet(&b)),
        (Some(a), _) => SheetSel::Named(sheet(&a)),
        _ => SheetSel::Current,
    };
    let kind = match (first, last) {
        (End::Cell(a), None) => RefKind::Cell(a),
        (End::Cell(a), Some(End::Cell(b))) => {
            // Suites with other limits write a whole column as every one of its cells.
            if a.row == 0 && b.row == gridcraft_core::MAX_ROWS - 1 {
                RefKind::Cols(a.col, a.col_abs, b.col, b.col_abs)
            } else if a.col == 0 && b.col == gridcraft_core::MAX_COLS - 1 {
                RefKind::Rows(a.row, a.row_abs, b.row, b.row_abs)
            } else if a == b && matches!(sel, SheetSel::Span(..)) {
                // One cell through several sheets.
                RefKind::Cell(a)
            } else {
                RefKind::Range(a, b)
            }
        }
        (End::Col(a, x), Some(End::Col(b, y))) => RefKind::Cols(a, x, b, y),
        (End::Row(a, x), Some(End::Row(b, y))) => RefKind::Rows(a, x, b, y),
        _ => return None,
    };
    Some(Reference { sheet: sel, kind })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round(excel: &str) -> (String, String) {
        let e = gridcraft_formula::parse(excel).unwrap();
        let odf = write(&e, &crate::fmla::text_to_file(excel));
        let back = read(&odf, &str::to_string).unwrap_or_else(|| panic!("{odf} does not read"));
        (odf, gridcraft_formula::print(&back))
    }

    #[test]
    fn formulas_survive_open_formula() {
        for excel in [
            "SUM(A1:B2,$C$3)*2^-1",
            "IF(A1>=10,\"a \"\"b\"\"\",Sheet2!B3&\"x\")",
            "SUM('My Sheet'!A1:B2,'It''s'!A:B,3:4)",
            "SUM(Jan:Dec!B2)",
            "SUM((A1:A3,C1:C3))",
            "SUM(A1:C3 B2:D4)",
            "{1,2;3,4}",
            "VLOOKUP(\"k\",Data!$A$1:$C$9,3,FALSE)",
            "IF(A1,,#N/A)+50%",
            "XLOOKUP(1,A:A,B:B)+CEILING(A1,5)+F.DIST(1,2,3,TRUE)+FDIST(1,2,3)+NORMSDIST(0)",
            "Rate*1.5E+20",
            "SUM(A1#)",
            "SUM(Sales[Total])",
            "SUM('[1]Other'!A1:A3)",
        ] {
            let (odf, back) = round(excel);
            assert_eq!(back, excel, "{odf}");
        }
    }

    /// What another suite reads: the names and signs OpenFormula defines, not ours.
    #[test]
    fn formulas_use_open_formula_names() {
        let odf = |s: &str| write(&gridcraft_formula::parse(s).unwrap(), s);
        assert_eq!(odf("SUM(A1:B2,'My Sheet'!$C$3)"), "of:=SUM([.A1:.B2];[$'My Sheet'.$C$3])");
        assert_eq!(odf("STDEV.S(A:A)"), "of:=COM.MICROSOFT.STDEV.S([.A:.A])");
        assert_eq!(odf("FINV(1,2,3)"), "of:=LEGACY.FINV(1;2;3)");
        assert!(odf("SUM(A1#)").starts_with("msoxl:="));
    }

    #[test]
    fn unreadable_formulas_are_refused() {
        for bad in ["of:=A1*2", "of:=['file:///a.ods'#$S.A1]", "of:=SUM(", "of:=\"open", "xyz:=1", "of:=[.A0]", "of:=[", "of:=SUM([.A1]~[.B1])"] {
            assert!(read(bad, &str::to_string).is_none(), "{bad}");
        }
    }
}
