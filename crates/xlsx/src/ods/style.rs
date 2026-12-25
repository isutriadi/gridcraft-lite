//! Cell formats as OpenDocument `table-cell` styles (ODF 1.3 Part 3, §17.18, §17.6, §16.29.28),
//! and back.

use std::fmt::Write as _;

use craft_odf::style::Styles;
use craft_odf::units::{angle_deg, border, length_pt, rgb};
use craft_xml::esc_attr;
use gridcraft_model::style::{
    BorderLine, BorderStyle, Borders, Color, Fill, HAlign, NumFmt, PatternType, ReadingOrder, Style, Theme, Underline, VAlign, VertAlign,
};

use super::numfmt;

const CELL: &str = "style:table-cell-properties";
const PARAGRAPH: &str = "style:paragraph-properties";
const TEXT: &str = "style:text-properties";

/// One indent level: three spaces of the usual body font, as Excel has it.
const INDENT_PT: f64 = 7.5;

/// The property element and attribute, and what it says.
type Property = (&'static str, &'static str, String);

fn hex(c: Color, theme: &Theme) -> Option<String> {
    c.hex(theme).map(|h| h.to_ascii_lowercase())
}

/// How much of a cell a pattern's foreground covers.
fn coverage(p: PatternType) -> f64 {
    match p {
        PatternType::None => 0.0,
        PatternType::Solid => 1.0,
        PatternType::Gray75 => 0.75,
        PatternType::Gray50
        | PatternType::DarkHorizontal
        | PatternType::DarkVertical
        | PatternType::DarkDown
        | PatternType::DarkUp
        | PatternType::DarkGrid => 0.5,
        PatternType::DarkTrellis => 0.75,
        PatternType::Gray25 | PatternType::LightHorizontal | PatternType::LightVertical | PatternType::LightDown | PatternType::LightUp => 0.25,
        PatternType::LightGrid | PatternType::LightTrellis => 0.4,
        PatternType::Gray125 => 0.125,
        PatternType::Gray0625 => 0.0625,
    }
}

/// OpenDocument cells have one background colour: a pattern becomes the shade it looks like.
fn background(f: &Fill, theme: &Theme) -> String {
    if f.pattern == PatternType::None {
        return "transparent".into();
    }
    let share = coverage(f.pattern);
    // Without a colour, a solid fill is white and a pattern is drawn in black.
    let fg = f.fg.resolve(theme).unwrap_or(if f.pattern == PatternType::Solid { [255; 3] } else { [0; 3] });
    let bg = f.bg.resolve(theme).unwrap_or([255; 3]);
    let mixed = std::array::from_fn::<u8, 3, _>(|i| {
        let at = |c: [u8; 3]| f64::from(c.get(i).copied().unwrap_or(0));
        (at(fg) * share + at(bg) * (1.0 - share)).round() as u8
    });
    let [r, g, b] = mixed;
    format!("#{r:02x}{g:02x}{b:02x}")
}

fn line(b: &BorderLine, theme: &Theme) -> String {
    let (width, style) = match b.style {
        BorderStyle::None => return "none".into(),
        BorderStyle::Hair => ("0.06pt", "solid"),
        BorderStyle::Thin => ("0.74pt", "solid"),
        BorderStyle::Medium => ("1.76pt", "solid"),
        BorderStyle::Thick => ("2.49pt", "solid"),
        BorderStyle::Double => ("2.49pt", "double"),
        BorderStyle::Dotted => ("0.74pt", "dotted"),
        BorderStyle::Dashed => ("0.74pt", "dashed"),
        BorderStyle::MediumDashed => ("1.76pt", "dashed"),
        BorderStyle::DashDot => ("0.74pt", "dash-dot"),
        BorderStyle::MediumDashDot | BorderStyle::SlantDashDot => ("1.76pt", "dash-dot"),
        BorderStyle::DashDotDot => ("0.74pt", "dash-dot-dot"),
        BorderStyle::MediumDashDotDot => ("1.76pt", "dash-dot-dot"),
    };
    format!("{width} {style} {}", hex(b.color, theme).unwrap_or_else(|| "#000000".into()))
}

/// Everything `s` says, on or off, so that a style can be written as what differs from another.
fn properties(s: &Style, theme: &Theme) -> Vec<Property> {
    let on = |b: bool, yes: &str, no: &str| if b { yes } else { no }.to_string();
    let (a, f, b) = (&s.align, &s.font, &s.borders);
    let mut p: Vec<Property> = vec![
        (CELL, "fo:background-color", background(&s.fill, theme)),
        (CELL, "fo:border-left", line(&b.left, theme)),
        (CELL, "fo:border-right", line(&b.right, theme)),
        (CELL, "fo:border-top", line(&b.top, theme)),
        (CELL, "fo:border-bottom", line(&b.bottom, theme)),
        (CELL, "style:diagonal-tl-br", line(&b.diag_down, theme)),
        (CELL, "style:diagonal-bl-tr", line(&b.diag_up, theme)),
        (CELL, "fo:wrap-option", on(a.wrap, "wrap", "no-wrap")),
        (CELL, "style:shrink-to-fit", a.shrink.to_string()),
        (CELL, "style:repeat-content", (a.h == HAlign::Fill).to_string()),
        (CELL, "style:text-align-source", on(a.h == HAlign::General, "value-type", "fix")),
        (CELL, "style:direction", on(a.rotation == 255, "ttb", "ltr")),
        // Degrees are counted all the way round.
        (CELL, "style:rotation-angle", if a.rotation == 255 { 0 } else { i32::from(a.rotation).rem_euclid(360) }.to_string()),
        (
            CELL,
            "style:vertical-align",
            match a.v {
                VAlign::Top => "top",
                VAlign::Center => "middle",
                VAlign::Bottom => "bottom",
                VAlign::Justify | VAlign::Distributed => "justify",
            }
            .into(),
        ),
        (
            CELL,
            "style:cell-protect",
            match (s.protection.locked, s.protection.hidden) {
                (true, true) => "protected formula-hidden",
                (true, false) => "protected",
                (false, true) => "formula-hidden",
                (false, false) => "none",
            }
            .into(),
        ),
        (
            PARAGRAPH,
            "fo:text-align",
            match a.h {
                // LibreOffice takes any alignment here for the cell's own, whatever its source.
                HAlign::General => "",
                HAlign::Left | HAlign::Fill => "start",
                HAlign::Center | HAlign::CenterAcross => "center",
                HAlign::Right => "end",
                HAlign::Justify | HAlign::Distributed => "justify",
            }
            .into(),
        ),
        (PARAGRAPH, "fo:margin-left", format!("{}pt", f64::from(a.indent) * INDENT_PT)),
        (
            PARAGRAPH,
            "style:writing-mode",
            match a.reading_order {
                Some(ReadingOrder::LeftToRight) => "lr-tb",
                Some(ReadingOrder::RightToLeft) => "rl-tb",
                Some(ReadingOrder::Context) | None => "page",
            }
            .into(),
        ),
        (TEXT, "style:font-name", f.name.clone()),
        (TEXT, "fo:font-size", format!("{}pt", f.size)),
        (TEXT, "fo:font-weight", on(f.bold, "bold", "normal")),
        (TEXT, "fo:font-style", on(f.italic, "italic", "normal")),
        (TEXT, "style:text-underline-style", on(f.underline == Underline::None, "none", "solid")),
        (TEXT, "style:text-line-through-style", on(f.strike, "solid", "none")),
        (TEXT, "style:text-outline", f.outline.to_string()),
        (TEXT, "fo:text-shadow", on(f.shadow, "1pt 1pt", "none")),
        (
            TEXT,
            "style:text-position",
            match f.vert {
                VertAlign::Baseline => "0% 100%",
                VertAlign::Superscript => "super 58%",
                VertAlign::Subscript => "sub 58%",
            }
            .into(),
        ),
    ];
    if f.underline != Underline::None {
        let double = matches!(f.underline, Underline::Double | Underline::DoubleAccounting);
        p.push((TEXT, "style:text-underline-type", on(double, "double", "single")));
        p.push((TEXT, "style:text-underline-width", "auto".into()));
        p.push((TEXT, "style:text-underline-color", "font-color".into()));
    }
    match hex(f.color, theme) {
        Some(c) => p.push((TEXT, "fo:color", c)),
        None => p.push((TEXT, "style:use-window-font-color", "true".into())),
    }
    for (attr, side) in ["fo:padding-left", "fo:padding-right", "fo:padding-top", "fo:padding-bottom"].into_iter().zip(a.padding) {
        if let Some(v) = side {
            p.push((CELL, attr, format!("{}pt", f64::from(v) / 100.0)));
        }
    }
    // The same weight, slope and size for Asian and complex text.
    for (attr, asian, complex) in [
        ("style:font-name", "style:font-name-asian", "style:font-name-complex"),
        ("fo:font-size", "style:font-size-asian", "style:font-size-complex"),
        ("fo:font-weight", "style:font-weight-asian", "style:font-weight-complex"),
        ("fo:font-style", "style:font-style-asian", "style:font-style-complex"),
    ] {
        if let Some(v) = p.iter().find(|(_, a, _)| *a == attr).map(|(_, _, v)| v.clone()) {
            p.push((TEXT, asian, v.clone()));
            p.push((TEXT, complex, v));
        }
    }
    p
}

/// The property elements of `s`: all of them, or only what differs from `parent`.
pub(super) fn write(out: &mut String, s: &Style, parent: Option<&Style>, theme: &Theme) {
    let inherited = parent.map(|p| properties(p, theme)).unwrap_or_default();
    let own: Vec<Property> = properties(s, theme).into_iter().filter(|p| !p.2.is_empty() && !inherited.contains(p)).collect();
    for group in [CELL, PARAGRAPH, TEXT] {
        let mut attrs = own.iter().filter(|(g, _, _)| *g == group).peekable();
        if attrs.peek().is_none() {
            continue;
        }
        let _ = write!(out, "<{group}");
        for (_, name, value) in attrs {
            let _ = write!(out, " {name}=\"{}\"", esc_attr(value));
        }
        out.push_str("/>");
    }
}

// ---------------------------------------------------------------------------------- reading

fn read_line(s: Option<&str>) -> BorderLine {
    let Some(b) = s.map(border).filter(|b| !b.is_none()) else { return BorderLine::default() };
    let width = b.width.unwrap_or(0.75);
    let medium = width >= 1.25;
    let style = match b.style.as_str() {
        "double" | "double-thin" => BorderStyle::Double,
        "dotted" => BorderStyle::Dotted,
        "dashed" | "fine-dashed" if medium => BorderStyle::MediumDashed,
        "dashed" | "fine-dashed" => BorderStyle::Dashed,
        "dash-dot" if medium => BorderStyle::MediumDashDot,
        "dash-dot" => BorderStyle::DashDot,
        "dash-dot-dot" if medium => BorderStyle::MediumDashDotDot,
        "dash-dot-dot" => BorderStyle::DashDotDot,
        _ if width < 0.2 => BorderStyle::Hair,
        _ if width < 1.25 => BorderStyle::Thin,
        _ if width < 2.2 => BorderStyle::Medium,
        _ => BorderStyle::Thick,
    };
    // Black is the colour of a line without one.
    BorderLine { style, color: b.color.filter(|c| *c != 0).map_or(Color::Auto, Color::Rgb) }
}

/// The text's colour: from the nearest style that states one, or that it is the window's own.
fn read_color(styles: &Styles, name: Option<&str>) -> Color {
    let chain = name.map(|n| styles.chain("table-cell", n)).unwrap_or_default();
    for s in chain.into_iter().chain(styles.default_style("table-cell")) {
        if s.properties.get(TEXT, "style:use-window-font-color") == Some("true") {
            return Color::Auto;
        }
        if let Some(c) = s.properties.get(TEXT, "fo:color").and_then(rgb) {
            return Color::Rgb(c);
        }
    }
    Color::Auto
}

/// The format of the cell style `name` (`None`: the document's default).
pub(super) fn read(styles: &Styles, name: Option<&str>) -> Style {
    let p = styles.resolve("table-cell", name);
    let mut s = Style::default();
    let cell = |a: &str| p.get(CELL, a);
    let text = |a: &str| p.get(TEXT, a);
    let is = |v: Option<&str>, on: &str| v == Some(on);

    if let Some(c) = cell("fo:background-color").and_then(rgb) {
        s.fill = Fill::solid(Color::Rgb(c));
    }
    let all = cell("fo:border");
    let side = |a: &str| read_line(cell(a).or(all));
    s.borders = Borders {
        left: side("fo:border-left"),
        right: side("fo:border-right"),
        top: side("fo:border-top"),
        bottom: side("fo:border-bottom"),
        diag_down: read_line(cell("style:diagonal-tl-br")),
        diag_up: read_line(cell("style:diagonal-bl-tr")),
    };
    let a = &mut s.align;
    a.wrap = is(cell("fo:wrap-option"), "wrap");
    a.shrink = is(cell("style:shrink-to-fit"), "true");
    let align = p.get(PARAGRAPH, "fo:text-align");
    a.h = if is(cell("style:repeat-content"), "true") {
        HAlign::Fill
    } else if is(cell("style:text-align-source"), "value-type") {
        HAlign::General
    } else {
        match align {
            Some("start" | "left") => HAlign::Left,
            Some("center") => HAlign::Center,
            Some("end" | "right") => HAlign::Right,
            Some("justify") => HAlign::Justify,
            _ => HAlign::General,
        }
    };
    a.v = match cell("style:vertical-align") {
        Some("top") => VAlign::Top,
        Some("middle") => VAlign::Center,
        Some("justify") => VAlign::Justify,
        _ => VAlign::Bottom,
    };
    if let Some(m) = p.get(PARAGRAPH, "fo:margin-left").and_then(length_pt) {
        a.indent = (m / INDENT_PT).round().clamp(0.0, 250.0) as u8;
    }
    a.rotation = if is(cell("style:direction"), "ttb") {
        255
    } else {
        // Excel turns text a quarter each way at most.
        let deg = cell("style:rotation-angle").and_then(angle_deg).unwrap_or(0.0).rem_euclid(360.0);
        if deg <= 180.0 { deg.min(90.0) as i16 } else { (deg - 360.0).max(-90.0) as i16 }
    };
    a.reading_order = match p.get(PARAGRAPH, "style:writing-mode") {
        Some("rl-tb") => Some(ReadingOrder::RightToLeft),
        Some("lr-tb") => Some(ReadingOrder::LeftToRight),
        _ => None,
    };
    let around = cell("fo:padding");
    let pad = |a: &str| cell(a).or(around).and_then(length_pt).map(|v| (v * 100.0).round().clamp(0.0, 65535.0) as u16);
    a.padding = [pad("fo:padding-left"), pad("fo:padding-right"), pad("fo:padding-top"), pad("fo:padding-bottom")];
    if let Some(protect) = cell("style:cell-protect") {
        s.protection.locked = protect.contains("protected");
        s.protection.hidden = protect.contains("hidden");
    }

    let f = &mut s.font;
    if let Some(name) = text("style:font-name").and_then(|n| styles.font(n)).map(|f| f.family.as_str()).or_else(|| text("fo:font-family")) {
        let name = name.trim_matches(['\'', '"']);
        if !name.is_empty() {
            f.name = name.to_string();
            f.minor = name == gridcraft_model::DEFAULT_FONT;
        }
    }
    if let Some(size) = text("fo:font-size").and_then(length_pt).filter(|v| (1.0..=409.0).contains(v)) {
        f.size = size as f32;
    }
    let weight = text("fo:font-weight");
    f.bold = is(weight, "bold") || weight.and_then(|w| w.parse::<u32>().ok()).is_some_and(|w| w >= 600);
    f.italic = matches!(text("fo:font-style"), Some("italic" | "oblique"));
    if text("style:text-underline-style").is_some_and(|v| v != "none") {
        f.underline = if is(text("style:text-underline-type"), "double") { Underline::Double } else { Underline::Single };
    }
    f.strike = text("style:text-line-through-style").is_some_and(|v| v != "none");
    f.outline = is(text("style:text-outline"), "true");
    f.shadow = text("fo:text-shadow").is_some_and(|v| v != "none");
    let position = text("style:text-position").unwrap_or_default();
    f.vert = match position.split_whitespace().next() {
        Some("super") => VertAlign::Superscript,
        Some("sub") => VertAlign::Subscript,
        Some(v) if v.starts_with('-') => VertAlign::Subscript,
        Some(v) if v.ends_with('%') && !v.starts_with("0%") => VertAlign::Superscript,
        _ => VertAlign::Baseline,
    };
    f.color = read_color(styles, name);

    let data = name.map(|n| styles.chain("table-cell", n)).unwrap_or_default().into_iter().find_map(|s| s.data_style.clone());
    if let Some(code) = data.and_then(|d| styles.data_styles().format_code(&d)) {
        s.num_fmt = NumFmt::new(&numfmt::tidy(&code));
    }
    s
}
