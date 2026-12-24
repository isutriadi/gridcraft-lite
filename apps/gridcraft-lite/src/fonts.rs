//! Text from the system's TrueType files: hinted outlines, filled by the CPU and kept as small
//! coverage bitmaps. One glyph is drawn per character, without ligatures or script shaping.
use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

use ab_glyph_rasterizer::{Point, Rasterizer, point};
use skrifa::instance::{LocationRef, Size};
use skrifa::outline::{DrawSettings, HintingInstance, HintingOptions, OutlinePen};
use skrifa::{FontRef, MetadataProvider};

const DIRS: [&str; 6] = [
    "/usr/share/fonts/liberation",
    "/usr/share/fonts/truetype/liberation",
    "/usr/share/fonts/dejavu",
    "/usr/share/fonts/truetype/dejavu",
    "/usr/share/fonts/carlito",
    "/usr/share/fonts/truetype/crosextra",
];
/// Glyphs kept before the cache is emptied.
const MAX_GLYPHS: usize = 2048;

const SANS: usize = 0;
const SERIF: usize = 1;
const MONO: usize = 2;
const CARLITO: usize = 3;
const DEJAVU: usize = 4;
/// File names of each family: regular, bold, italic, bold italic.
const FILES: [[&str; 4]; 5] = [
    ["LiberationSans-Regular", "LiberationSans-Bold", "LiberationSans-Italic", "LiberationSans-BoldItalic"],
    ["LiberationSerif-Regular", "LiberationSerif-Bold", "LiberationSerif-Italic", "LiberationSerif-BoldItalic"],
    ["LiberationMono-Regular", "LiberationMono-Bold", "LiberationMono-Italic", "LiberationMono-BoldItalic"],
    ["Carlito-Regular", "Carlito-Bold", "Carlito-Italic", "Carlito-BoldItalic"],
    ["DejaVuSans", "DejaVuSans-Bold", "DejaVuSans-Oblique", "DejaVuSans-BoldOblique"],
];

/// A face at a whole pixel size.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Type {
    face: u8,
    px: u16,
}

/// The text of menus, buttons and boxes.
pub(crate) const UI: Type = Type { face: 0, px: 12 };
pub(crate) const UI_BOLD: Type = Type { face: 1, px: 12 };

impl Type {
    /// The installed face nearest to a workbook font. `size` is in pixels.
    pub fn new(name: &str, size: f32, bold: bool, italic: bool) -> Self {
        let name = name.to_ascii_lowercase();
        let any = |words: &[&str]| words.iter().any(|w| name.contains(w));
        let family = if any(&["calibri", "carlito"]) {
            CARLITO
        } else if any(&["courier", "mono", "consolas"]) {
            MONO
        } else if any(&["times", "serif", "cambria", "georgia", "garamond", "palatino", "book antiqua"]) && !name.contains("sans") {
            SERIF
        } else if any(&["dejavu", "verdana", "tahoma"]) {
            DEJAVU
        } else {
            SANS
        };
        Self { face: (family * 4 + usize::from(bold) + 2 * usize::from(italic)) as u8, px: size.round().clamp(4.0, 400.0) as u16 }
    }

    pub fn px(self) -> i32 {
        i32::from(self.px)
    }

    pub fn resized(self, px: i32) -> Self {
        Self { px: px.clamp(4, 400) as u16, ..self }
    }
}

/// Coverage of one glyph, placed from the pen on the baseline.
#[derive(Default)]
pub(crate) struct Glyph {
    pub left: i32,
    /// Rows above the baseline.
    pub top: i32,
    pub w: i32,
    pub h: i32,
    pub advance: i32,
    pub alpha: Vec<u8>,
}

struct Sized {
    hints: Option<HintingInstance>,
    ascent: i32,
    descent: i32,
}

pub(crate) struct Fonts {
    /// Font files by face. The inner `None` is a file that is not installed.
    files: HashMap<u8, Option<Arc<Vec<u8>>>>,
    sizes: HashMap<Type, Sized>,
    glyphs: HashMap<(Type, char), Arc<Glyph>>,
}

/// The program's fonts. Take the lock for one drawing or measuring call only.
pub(crate) fn fonts() -> MutexGuard<'static, Fonts> {
    static FONTS: OnceLock<Mutex<Fonts>> = OnceLock::new();
    let new = || Mutex::new(Fonts { files: HashMap::new(), sizes: HashMap::new(), glyphs: HashMap::new() });
    FONTS.get_or_init(new).lock().unwrap_or_else(PoisonError::into_inner)
}

/// Whether any text can be drawn.
pub(crate) fn installed() -> bool {
    fonts().file(UI.face).is_some()
}

fn read(name: &str) -> Option<Vec<u8>> {
    DIRS.iter().find_map(|dir| std::fs::read(format!("{dir}/{name}.ttf")).ok()).filter(|data| FontRef::new(data).is_ok())
}

impl Fonts {
    /// The face's file, or the nearest installed one.
    fn file(&mut self, face: u8) -> Option<Arc<Vec<u8>>> {
        if let Some(known) = self.files.get(&face) {
            return known.clone();
        }
        let (family, style) = (usize::from(face / 4), face % 4);
        let own = FILES.get(family).and_then(|f| f.get(usize::from(style))).and_then(|n| read(n)).map(Arc::new);
        let file = own.or_else(|| match (family, style) {
            // Without an italic or bold file, take the upright or the regular one.
            (DEJAVU, 0) => self.file((SANS * 4) as u8).filter(|_| read(FILES[SANS][0]).is_some()),
            (DEJAVU, 1) => self.file((DEJAVU * 4) as u8),
            (DEJAVU, _) => self.file((DEJAVU * 4) as u8 + style - 2),
            (CARLITO, _) => self.file((SANS * 4) as u8 + style),
            _ => self.file((DEJAVU * 4) as u8 + style),
        });
        self.files.insert(face, file.clone());
        file
    }

    fn sized(&mut self, t: Type) -> &Sized {
        if !self.sizes.contains_key(&t) {
            let mut sized = Sized { hints: None, ascent: t.px() * 9 / 10, descent: t.px() * 2 / 10 };
            if let Some(data) = self.file(t.face)
                && let Ok(font) = FontRef::new(&data)
            {
                let size = Size::new(f32::from(t.px));
                let m = font.metrics(size, LocationRef::default());
                (sized.ascent, sized.descent) = (m.ascent.round() as i32, (-m.descent).round() as i32);
                sized.hints = HintingInstance::new(&font.outline_glyphs(), size, LocationRef::default(), HintingOptions::default()).ok();
            }
            self.sizes.insert(t, sized);
        }
        &self.sizes[&t]
    }

    /// Pixels above and below the baseline.
    pub fn line(&mut self, t: Type) -> (i32, i32) {
        let s = self.sized(t);
        (s.ascent, s.descent)
    }

    pub fn glyph(&mut self, t: Type, c: char) -> Arc<Glyph> {
        if let Some(g) = self.glyphs.get(&(t, c)) {
            return g.clone();
        }
        if self.glyphs.len() >= MAX_GLYPHS {
            self.glyphs.clear();
        }
        // Characters the face lacks come from DejaVu Sans, which covers far more of Unicode.
        let other = Type { face: (DEJAVU * 4) as u8, ..t };
        let g = self.raster(t, c, false).or_else(|| self.raster(other, c, false)).or_else(|| self.raster(t, c, true));
        let g = Arc::new(g.unwrap_or_else(|| Glyph { advance: t.px() / 2, ..Glyph::default() }));
        self.glyphs.insert((t, c), g.clone());
        g
    }

    /// `any` draws the face's box for a character it does not have.
    fn raster(&mut self, t: Type, c: char, any: bool) -> Option<Glyph> {
        let data = self.file(t.face)?;
        let font = FontRef::new(&data).ok()?;
        let id = font.charmap().map(c).or(any.then_some(skrifa::GlyphId::NOTDEF))?;
        let size = Size::new(f32::from(t.px));
        let advance = font.glyph_metrics(size, LocationRef::default()).advance_width(id).unwrap_or(0.0);
        let mut glyph = Glyph { advance: advance.round() as i32, ..Glyph::default() };
        let Some(outline) = font.outline_glyphs().get(id) else { return Some(glyph) };
        let mut path = Path::default();
        let hinted = match &self.sized(t).hints {
            Some(hints) => outline.draw(DrawSettings::hinted(hints, false), &mut path).ok(),
            None => None,
        };
        match hinted {
            Some(m) => {
                if let Some(w) = m.advance_width {
                    glyph.advance = w.round() as i32;
                }
            }
            None => {
                path = Path::default();
                outline.draw(DrawSettings::unhinted(size, LocationRef::default()), &mut path).ok()?;
            }
        }
        path.fill(&mut glyph);
        Some(glyph)
    }

    pub fn width(&mut self, t: Type, text: &str) -> i32 {
        text.chars().map(|c| self.glyph(t, c).advance).sum()
    }
}

/// Outline segments in pixels, y up.
#[derive(Default)]
struct Path {
    parts: Vec<Part>,
    start: Point,
    at: Point,
}

enum Part {
    Line(Point, Point),
    Quad(Point, Point, Point),
    Cubic(Point, Point, Point, Point),
}

impl OutlinePen for Path {
    fn move_to(&mut self, x: f32, y: f32) {
        self.start = point(x, y);
        self.at = self.start;
    }
    fn line_to(&mut self, x: f32, y: f32) {
        let to = point(x, y);
        self.parts.push(Part::Line(self.at, to));
        self.at = to;
    }
    fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        let to = point(x, y);
        self.parts.push(Part::Quad(self.at, point(cx, cy), to));
        self.at = to;
    }
    fn curve_to(&mut self, ax: f32, ay: f32, bx: f32, by: f32, x: f32, y: f32) {
        let to = point(x, y);
        self.parts.push(Part::Cubic(self.at, point(ax, ay), point(bx, by), to));
        self.at = to;
    }
    fn close(&mut self) {
        if self.at != self.start {
            self.parts.push(Part::Line(self.at, self.start));
            self.at = self.start;
        }
    }
}

impl Path {
    fn points(&self) -> impl Iterator<Item = Point> + '_ {
        self.parts.iter().flat_map(|p| match *p {
            Part::Line(a, b) => [a, b, a, b],
            Part::Quad(a, b, c) => [a, b, c, c],
            Part::Cubic(a, b, c, d) => [a, b, c, d],
        })
    }

    fn fill(&self, glyph: &mut Glyph) {
        let bound = |f: fn(f32, f32) -> f32, of: fn(Point) -> f32| self.points().map(of).reduce(f);
        let (Some(x0), Some(x1), Some(y0), Some(y1)) =
            (bound(f32::min, |p| p.x), bound(f32::max, |p| p.x), bound(f32::min, |p| p.y), bound(f32::max, |p| p.y))
        else {
            return;
        };
        let (left, top) = (x0.floor(), y1.ceil());
        let (w, h) = ((x1.ceil() - left) as usize, (top - y0.floor()) as usize);
        if w == 0 || h == 0 || w > 2048 || h > 2048 {
            return;
        }
        let mut fill = Rasterizer::new(w, h);
        let to = |p: Point| point(p.x - left, top - p.y);
        for part in &self.parts {
            match *part {
                Part::Line(a, b) => fill.draw_line(to(a), to(b)),
                Part::Quad(a, b, c) => fill.draw_quad(to(a), to(b), to(c)),
                Part::Cubic(a, b, c, d) => fill.draw_cubic(to(a), to(b), to(c), to(d)),
            }
        }
        glyph.alpha = vec![0; w * h];
        fill.for_each_pixel(|i, v| {
            if let Some(a) = glyph.alpha.get_mut(i) {
                *a = (v.clamp(0.0, 1.0) * 255.0) as u8;
            }
        });
        (glyph.left, glyph.top, glyph.w, glyph.h) = (left as i32, top as i32, w as i32, h as i32);
    }
}

#[cfg(test)]
mod tests {
    use super::{Type, UI, UI_BOLD, fonts, installed};

    #[test]
    fn faces_differ_and_missing_ones_fall_back() {
        assert!(installed(), "these tests need the Liberation or DejaVu fonts");
        let mut f = fonts();
        assert!(f.width(UI_BOLD, "Neraca Saldo") > f.width(UI, "Neraca Saldo"));
        assert!(f.width(UI.resized(24), "Total") > f.width(UI, "Total"));
        for name in ["Calibri", "Arial", "Times New Roman", "Courier New", "Tahoma", "No Such Font"] {
            for (bold, italic) in [(false, false), (true, false), (false, true), (true, true)] {
                let t = Type::new(name, 14.0, bold, italic);
                assert!(f.width(t, "Rp1.250") > 0 && f.line(t).0 > 0, "{name}");
            }
        }
        // An arrow is not in Liberation Mono's Latin set on every system, yet it always has a shape.
        assert!(!f.glyph(UI, '→').alpha.is_empty());
    }
}
