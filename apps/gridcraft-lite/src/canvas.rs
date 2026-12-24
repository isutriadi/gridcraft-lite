//! Window-sized software canvas: flat fills, bevels, indexed icons and cached interface text.
use crate::fonts::{Type, UI, UI_BOLD, fonts};
use crate::icons::{self, Icon};

pub(crate) const FACE: u32 = 0xd4d0c8;
pub(crate) const LIGHT: u32 = 0xffffff;
pub(crate) const SHADE: u32 = 0x808080;
pub(crate) const DARK: u32 = 0x404040;
pub(crate) const INK: u32 = 0x000000;
pub(crate) const SELECT: u32 = 0x0a246a;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct R {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl R {
    pub fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w: w.max(0), h: h.max(0) }
    }
    pub fn right(self) -> i32 {
        self.x + self.w
    }
    pub fn bottom(self) -> i32 {
        self.y + self.h
    }
    pub fn empty(self) -> bool {
        self.w <= 0 || self.h <= 0
    }
    pub fn has(self, x: i32, y: i32) -> bool {
        x >= self.x && x < self.right() && y >= self.y && y < self.bottom()
    }
    pub fn cut(self, o: Self) -> Self {
        let (x, y) = (self.x.max(o.x), self.y.max(o.y));
        let (w, h) = (self.right().min(o.right()) - x, self.bottom().min(o.bottom()) - y);
        // Nothing shared: no rows either, so callers never index past the canvas.
        if w <= 0 || h <= 0 { Self::new(x, y, 0, 0) } else { Self::new(x, y, w, h) }
    }
    pub fn join(self, o: Self) -> Self {
        if self.empty() {
            return o;
        }
        if o.empty() {
            return self;
        }
        let (x, y) = (self.x.min(o.x), self.y.min(o.y));
        Self::new(x, y, self.right().max(o.right()) - x, self.bottom().max(o.bottom()) - y)
    }
    pub fn inset(self, d: i32) -> Self {
        Self::new(self.x + d, self.y + d, self.w - 2 * d, self.h - 2 * d)
    }
}

/// Height of an interface line and its baseline from the top.
const LABEL_H: i32 = 18;
const LABEL_BASE: i32 = 13;

fn blend(under: u32, over: u32, alpha: u8) -> u32 {
    let a = u32::from(alpha);
    let mix = |shift: u32| {
        let (u, o) = ((under >> shift) & 255, (over >> shift) & 255);
        ((u * (255 - a) + o * a + 127) / 255) << shift
    };
    mix(16) | mix(8) | mix(0)
}

pub(crate) struct Canvas {
    pub w: i32,
    pub h: i32,
    pub px: Vec<u32>,
    clip: R,
}

impl Canvas {
    pub fn new(w: i32, h: i32) -> Self {
        Self { w, h, px: vec![FACE; (w * h) as usize], clip: R::new(0, 0, w, h) }
    }

    pub fn resize(&mut self, w: i32, h: i32) {
        (self.w, self.h) = (w, h);
        self.px.clear();
        self.px.resize((w * h) as usize, FACE);
        self.clip = self.bounds();
    }

    pub fn bounds(&self) -> R {
        R::new(0, 0, self.w, self.h)
    }

    /// Limit drawing to `r` and return the previous limit.
    pub fn clip(&mut self, r: R) -> R {
        let old = self.clip;
        self.clip = r.cut(self.bounds());
        old
    }

    pub fn clipped(&self, r: R) -> R {
        r.cut(self.clip)
    }

    pub fn row(&mut self, x: i32, y: i32, w: i32) -> &mut [u32] {
        let at = (y * self.w + x) as usize;
        &mut self.px[at..at + w as usize]
    }

    pub fn fill(&mut self, r: R, color: u32) {
        let r = r.cut(self.clip);
        for y in r.y..r.bottom() {
            self.row(r.x, y, r.w).fill(color);
        }
    }

    /// Copy a picture as large as `r`, row by row.
    pub fn paste(&mut self, r: R, pixels: &[u32]) {
        let seen = r.cut(self.clip);
        if seen.empty() {
            return;
        }
        for y in seen.y..seen.bottom() {
            let from = ((y - r.y) * r.w + seen.x - r.x) as usize;
            if let Some(row) = pixels.get(from..from + seen.w as usize) {
                self.row(seen.x, y, seen.w).copy_from_slice(row);
            }
        }
    }

    /// Mix every pixel half and half with `color`.
    pub fn tint(&mut self, r: R, color: u32) {
        let r = r.cut(self.clip);
        let half = (color >> 1) & 0x7f7f7f;
        for y in r.y..r.bottom() {
            for p in self.row(r.x, y, r.w) {
                *p = ((*p >> 1) & 0x7f7f7f) + half;
            }
        }
    }

    /// A box of dashes, for copied cells and references being typed.
    pub fn dashed(&mut self, r: R, color: u32) {
        for (at, w, h) in [((r.x, r.y), r.w, 0), ((r.x, r.bottom() - 1), r.w, 0), ((r.x, r.y), 0, r.h), ((r.right() - 1, r.y), 0, r.h)] {
            for d in (0..w.max(h)).step_by(6) {
                let (x, y) = if h == 0 { (at.0 + d, at.1) } else { (at.0, at.1 + d) };
                let len = 4.min(w.max(h) - d);
                self.fill(if h == 0 { R::new(x, y, len, 1) } else { R::new(x, y, 1, len) }, color);
            }
        }
    }

    /// A box drawn with lines `width` pixels wide.
    pub fn frame(&mut self, r: R, width: i32, color: u32) {
        self.fill(R::new(r.x, r.y, r.w, width), color);
        self.fill(R::new(r.x, r.bottom() - width, r.w, width), color);
        self.fill(R::new(r.x, r.y, width, r.h), color);
        self.fill(R::new(r.right() - width, r.y, width, r.h), color);
    }

    /// One-pixel box, light on two sides and dark on the others.
    pub fn edge(&mut self, r: R, top: u32, bottom: u32) {
        self.fill(R::new(r.x, r.y, r.w, 1), top);
        self.fill(R::new(r.x, r.y, 1, r.h), top);
        self.fill(R::new(r.x, r.bottom() - 1, r.w, 1), bottom);
        self.fill(R::new(r.right() - 1, r.y, 1, r.h), bottom);
    }

    pub fn raised(&mut self, r: R) {
        self.fill(r, FACE);
        self.edge(r, LIGHT, DARK);
        self.edge(r.inset(1), FACE, SHADE);
    }

    pub fn sunken(&mut self, r: R, color: u32) {
        self.fill(r, color);
        self.edge(r, SHADE, LIGHT);
        self.edge(r.inset(1), DARK, FACE);
    }

    pub fn button(&mut self, r: R, label: &str, focused: bool, down: bool) {
        if down {
            self.sunken(r, FACE)
        } else {
            self.raised(r)
        }
        let x = r.x + (r.w - self.width(label, false)) / 2 + i32::from(down);
        self.text(x, r.y + (r.h - LABEL_H) / 2 + i32::from(down), label, INK);
        if focused {
            self.dotted(r.inset(4));
        }
    }

    pub fn dotted(&mut self, r: R) {
        for x in (r.x..r.right()).step_by(2) {
            self.fill(R::new(x, r.y, 1, 1), INK);
            self.fill(R::new(x, r.bottom() - 1, 1, 1), INK);
        }
        for y in (r.y..r.bottom()).step_by(2) {
            self.fill(R::new(r.x, y, 1, 1), INK);
            self.fill(R::new(r.right() - 1, y, 1, 1), INK);
        }
    }

    pub fn width(&self, text: &str, bold: bool) -> i32 {
        fonts().width(if bold { UI_BOLD } else { UI }, text)
    }

    pub fn text(&mut self, x: i32, y: i32, text: &str, color: u32) {
        self.styled(x, y, text, color, false);
    }

    pub fn styled(&mut self, x: i32, y: i32, text: &str, color: u32, bold: bool) {
        self.write((x, y + LABEL_BASE), text, if bold { UI_BOLD } else { UI }, color);
    }

    /// Text in any face, with its pen starting `at` on the baseline. Returns where the pen stops.
    pub fn write(&mut self, at: (i32, i32), text: &str, face: Type, color: u32) -> i32 {
        let (mut pen, base) = at;
        let mut fonts = fonts();
        for c in text.chars() {
            let g = fonts.glyph(face, c);
            let to = R::new(pen + g.left, base - g.top, g.w, g.h);
            let r = to.cut(self.clip);
            for row in r.y..r.bottom() {
                let from = ((row - to.y) * to.w + r.x - to.x) as usize;
                let alpha = &g.alpha[from..from + r.w as usize];
                for (p, a) in self.row(r.x, row, r.w).iter_mut().zip(alpha) {
                    if *a != 0 {
                        *p = blend(*p, color, *a);
                    }
                }
            }
            pen += g.advance;
        }
        pen
    }

    /// One pixel, if the clip allows it.
    pub fn dot(&mut self, x: i32, y: i32, color: u32, alpha: u8) {
        if self.clip.has(x, y)
            && let Some(p) = self.px.get_mut((y * self.w + x) as usize)
        {
            *p = blend(*p, color, alpha);
        }
    }

    /// Text cut off at `w` pixels.
    pub fn text_in(&mut self, r: R, text: &str, color: u32) {
        let old = self.clip(r.cut(self.clip));
        self.text(r.x, r.y + (r.h - LABEL_H) / 2, text, color);
        self.clip = old;
    }

    /// A label whose `&` marks the underlined access key.
    pub fn access(&mut self, x: i32, y: i32, label: &str, color: u32) {
        let Some(at) = label.find('&') else { return self.text(x, y, label, color) };
        let plain = label.replacen('&', "", 1);
        self.text(x, y, &plain, color);
        let from = self.width(&plain[..at], false);
        let key = plain[at..].chars().next().map_or(0, char::len_utf8);
        let to = self.width(&plain[..at + key], false);
        self.fill(R::new(x + from, y + LABEL_BASE + 1, to - from, 1), color);
    }

    pub fn icon(&mut self, x: i32, y: i32, icon: &Icon, mirror: bool, gray: bool) {
        icons::runs(icon, mirror, |color, left, row, width| {
            let ink = if gray { SHADE } else { icons::rgb(color) };
            if !gray || !matches!(color, 2 | 4 | 7 | 11) {
                self.fill(R::new(x + left as i32, y + row as i32, width as i32, 1), ink);
            }
        });
    }

    /// Small triangle pointing down (`dir` 1), up (-1), right (2) or left (-2).
    pub fn arrow(&mut self, cx: i32, cy: i32, dir: i32, color: u32) {
        for i in 0..4 {
            let half = 3 - i;
            let d = if dir > 0 { i - 1 } else { 1 - i };
            let r = if dir.abs() == 1 { R::new(cx - half, cy + d, 2 * half + 1, 1) } else { R::new(cx + d, cy - half, 1, 2 * half + 1) };
            self.fill(r, color);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Canvas, R, blend};

    #[test]
    fn drawing_stays_inside_the_clip() {
        let mut c = Canvas::new(40, 30);
        c.fill(c.bounds(), 0);
        c.clip(R::new(10, 5, 8, 6));
        c.fill(R::new(-20, -20, 200, 200), 0xffffff);
        c.text(0, 0, "Word processing", 0xff0000);
        for y in 0..30 {
            for x in 0..40 {
                assert!(R::new(10, 5, 8, 6).has(x, y) || c.px[(y * 40 + x) as usize] == 0, "{x},{y}");
            }
        }
        assert_ne!(c.px[5 * 40 + 10], 0);
    }

    #[test]
    fn blending_reaches_both_ends() {
        assert_eq!(blend(0x123456, 0xabcdef, 0), 0x123456);
        assert_eq!(blend(0x123456, 0xabcdef, 255), 0xabcdef);
    }
}
