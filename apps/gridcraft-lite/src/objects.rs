//! Charts, pictures and shapes over the cells. Each is drawn once into a bitmap and again only when
//! it changes, because a chart costs far more than the cells around it.
use std::collections::HashMap;

use gridcraft_chart::{ChartData, ChartLabels, HAlign, Measure, Prim, Rgba, VAlign};
use gridcraft_model::{Chart, Color, Image, ObjRef, Shape, ShapeKind, Sheet, Workbook};

use crate::canvas::{Canvas, INK, LIGHT, R};
use crate::fonts::{Type, fonts};
use crate::grid::Grid;
use crate::lang::tr;
use crate::paint::wrap;

/// Largest picture decoded, in pixels: more would not fit in the memory of a small machine.
const MAX_PICTURE: u64 = 12_000_000;
/// Longest side of an object's bitmap.
const MAX_SIDE: i32 = 2400;
const FONT: &str = "Arial";
const KNOB: i32 = 7;

/// What a bitmap was made from, to see whether it still holds.
#[derive(PartialEq)]
enum Source {
    /// With the tag of the region its numbers are written for.
    Chart(Box<Chart>, ChartData, &'static str),
    Picture(std::sync::Arc<Vec<u8>>),
    Shape(Box<Shape>, Rgba, Rgba),
}

struct Drawing {
    source: Source,
    size: (i32, i32),
    /// Straight RGBA, or nothing when the picture cannot be shown.
    pixels: Vec<u8>,
    texts: Vec<Prim>,
}

#[derive(Default)]
pub(crate) struct Objects {
    drawn: HashMap<ObjRef, Drawing>,
}

struct Metrics {
    zoom: f32,
}

impl Measure for Metrics {
    fn text_width(&self, text: &str, size: f32, bold: bool) -> f32 {
        fonts().width(Type::new(FONT, size * self.zoom, bold, false), text) as f32 / self.zoom
    }
    fn pixels_per_unit(&self) -> f32 {
        self.zoom
    }
}

/// The objects of a sheet from the back to the front.
pub(crate) fn all(sh: &Sheet) -> Vec<ObjRef> {
    let shapes = sh.shapes.iter().map(|s| s.id);
    sh.images.iter().map(|i| i.id).chain(shapes).chain(sh.charts.iter().map(|c| c.id)).filter_map(|id| sh.object_ref(id)).collect()
}

/// The object at a point, and the corner or side of the selected one that resizes it.
pub(crate) fn hit(g: &Grid, sh: &Sheet, x: i32, y: i32) -> Option<ObjRef> {
    all(sh).into_iter().rev().find(|o| sh.object_anchor(*o).is_some_and(|a| g.object(&a).has(x, y)))
}

/// Eight handles: a column and a row, each 0, 1 or 2, without the middle.
pub(crate) fn knobs(r: R) -> impl Iterator<Item = ((i32, i32), R)> {
    (0..9).filter(|i| *i != 4).map(move |i| {
        let (col, row) = (i % 3, i / 3);
        ((col, row), R::new(r.x + r.w * col / 2 - KNOB / 2, r.y + r.h * row / 2 - KNOB / 2, KNOB, KNOB))
    })
}

impl Objects {
    /// Draw every object of the sheet that shows, then the handles of the selected one.
    pub fn draw(&mut self, c: &mut Canvas, g: &Grid, wb: &Workbook, si: usize, selected: Option<(ObjRef, R)>) {
        let Some(sh) = wb.sheet(si) else { return };
        let objects = all(sh);
        self.drawn.retain(|o, _| objects.contains(o));
        let whole = c.clip(c.bounds());
        for (fr, fc, pane) in g.panes() {
            let clip = pane.cut(whole);
            if clip.empty() {
                continue;
            }
            c.clip(clip);
            for o in &objects {
                let Some(a) = sh.object_anchor(*o) else { continue };
                // An object belongs to the pane its first cell is in.
                if (a.cell.row < g.rows.freeze, a.cell.col < g.cols.freeze) != (fr, fc) {
                    continue;
                }
                let r = g.object(&a);
                if !r.cut(clip).empty() && r.w <= MAX_SIDE && r.h <= MAX_SIDE {
                    self.one(c, wb, si, *o, (r, g.zoom as f32));
                }
            }
        }
        c.clip(g.cells().cut(whole));
        if let Some((_, r)) = selected {
            c.dashed(r, INK);
            for (_, k) in knobs(r) {
                c.fill(k, INK);
                c.fill(k.inset(1), LIGHT);
            }
        }
        c.clip(whole);
    }

    fn one(&mut self, c: &mut Canvas, wb: &Workbook, si: usize, o: ObjRef, at: (R, f32)) {
        let (r, zoom) = at;
        let Some(source) = source(wb, si, o) else { return };
        let d = match self.drawn.remove(&o) {
            Some(d) if d.size == (r.w, r.h) && d.source == source => d,
            _ => render(source, (r.w, r.h), zoom),
        };
        if d.pixels.is_empty() {
            c.fill(r, 0xf0f0f0);
            c.edge(r, 0x808080, 0x808080);
        } else {
            blit(c, r, &d.pixels);
        }
        for t in &d.texts {
            text(c, (r.x, r.y), t, zoom);
        }
        self.drawn.insert(o, d);
    }
}

fn source(wb: &Workbook, si: usize, o: ObjRef) -> Option<Source> {
    let sh = wb.sheet(si)?;
    let rgba = |c: Color, auto: Rgba| c.resolve(&wb.theme).map_or(auto, |[r, g, b]| [r, g, b, 255]);
    if let Some(chart) = sh.charts.iter().find(|x| sh.object_ref(x.id) == Some(o)) {
        return Some(Source::Chart(Box::new(chart.clone()), gridcraft_chart::resolve(wb, si, chart), wb.region.tag));
    }
    if let Some(Image { data, .. }) = sh.images.iter().find(|x| sh.object_ref(x.id) == Some(o)) {
        return Some(Source::Picture(data.clone()));
    }
    let shape = sh.shapes.iter().find(|x| sh.object_ref(x.id) == Some(o))?;
    let clear = shape.format.no_fill || matches!(shape.kind, ShapeKind::WordArt | ShapeKind::Equation | ShapeKind::Ink);
    let fill = if clear { [0; 4] } else { rgba(shape.fill, [255; 4]) };
    let line = if shape.format.no_line || shape.kind == ShapeKind::WordArt { [0; 4] } else { rgba(shape.line, [0, 0, 0, 255]) };
    Some(Source::Shape(Box::new(shape.clone()), fill, line))
}

fn render(source: Source, size: (i32, i32), zoom: f32) -> Drawing {
    let (w, h) = size;
    let mut prims = Vec::new();
    let pixels;
    match &source {
        Source::Chart(chart, data, tag) => {
            let labels = ChartLabels { cumulative: tr("Cumulative %"), region: gridcraft_core::region::lookup(tag) };
            prims = gridcraft_chart::render_with_labels(chart, data, w as f32 / zoom, h as f32 / zoom, &Metrics { zoom }, &labels);
            let shapes: Vec<Prim> = prims.iter().filter(|p| !matches!(p, Prim::Text { .. })).map(|p| scaled(p, zoom)).collect();
            pixels = gridcraft_chart::rasterize(&shapes, w as u32, h as u32, [255; 4]);
        }
        Source::Picture(data) => pixels = picture(data, size).unwrap_or_default(),
        Source::Shape(shape, fill, line) => {
            let outline = outline(shape, (w as f32, h as f32), (*fill, *line), zoom);
            pixels = gridcraft_chart::rasterize(&outline, w as u32, h as u32, [255, 255, 255, 0]);
            prims = label(shape, (w as f32 / zoom, h as f32 / zoom), zoom);
        }
    }
    let texts = prims.into_iter().filter(|p| matches!(p, Prim::Text { .. })).collect();
    Drawing { source, size, pixels, texts }
}

/// A picture in the size it has on the screen.
fn picture(data: &[u8], (w, h): (i32, i32)) -> Option<Vec<u8>> {
    let read = || image::ImageReader::new(std::io::Cursor::new(data)).with_guessed_format().ok();
    let (pw, ph) = read()?.into_dimensions().ok()?;
    if u64::from(pw) * u64::from(ph) > MAX_PICTURE {
        return None;
    }
    let small = read()?.decode().ok()?.thumbnail_exact(w as u32, h as u32);
    Some(small.to_rgba8().into_raw())
}

fn scaled(p: &Prim, z: f32) -> Prim {
    let mut p = p.clone();
    let line = |s: &mut Option<(Rgba, f32)>| {
        if let Some(s) = s {
            s.1 *= z;
        }
    };
    match &mut p {
        Prim::Rect { x, y, w, h, stroke, radius, .. } => {
            [x, y, w, h, radius].into_iter().for_each(|v| *v *= z);
            line(stroke);
        }
        Prim::Line { pts, width, .. } => {
            pts.iter_mut().flatten().for_each(|v| *v *= z);
            *width *= z;
        }
        Prim::Polygon { pts, stroke, .. } => {
            pts.iter_mut().flatten().for_each(|v| *v *= z);
            line(stroke);
        }
        Prim::Wedge { cx, cy, r_outer, r_inner, stroke, .. } => {
            [cx, cy, r_outer, r_inner].into_iter().for_each(|v| *v *= z);
            line(stroke);
        }
        Prim::Circle { cx, cy, r, stroke, .. } => {
            [cx, cy, r].into_iter().for_each(|v| *v *= z);
            line(stroke);
        }
        Prim::Text { .. } => {}
    }
    p
}

/// A shape's lines and fill in pixels, turned about its middle.
fn outline(shape: &Shape, (w, h): (f32, f32), (fill, line): (Rgba, Rgba), zoom: f32) -> Vec<Prim> {
    let width = shape.format.stroke_width_pt().map_or(1.0, |pt| pt as f32 * 96.0 / 72.0) * zoom;
    let i = width / 2.0 + 0.5;
    let (sin, cos) = shape.rotation.to_radians().sin_cos();
    let turn = |[x, y]: [f32; 2]| {
        let (dx, dy) = (x - w / 2.0, y - h / 2.0);
        [w / 2.0 + dx * cos - dy * sin, h / 2.0 + dx * sin + dy * cos]
    };
    let closed = |pts: Vec<[f32; 2]>| vec![Prim::Polygon { pts: pts.into_iter().map(turn).collect(), fill, stroke: Some((line, width)) }];
    let open = |pts: Vec<[f32; 2]>| Prim::Line { pts: pts.into_iter().map(turn).collect(), color: line, width, dash: false };
    // Quarter circles around the corners of the box, in 32 steps.
    let round = |rx: f32, ry: f32| {
        (0..32)
            .map(|k| {
                let a = (k as f32 + 0.5) * std::f32::consts::TAU / 32.0;
                let (x, y) = (if a.cos() > 0.0 { w - i - rx } else { i + rx }, if a.sin() > 0.0 { h - i - ry } else { i + ry });
                [x + rx * a.cos(), y + ry * a.sin()]
            })
            .collect()
    };
    match shape.kind {
        ShapeKind::Ellipse => closed(round(w / 2.0 - i, h / 2.0 - i)),
        ShapeKind::RoundedRectangle => {
            let r = (w.min(h) / 6.0).max(1.0);
            closed(round(r, r))
        }
        ShapeKind::Triangle => closed(vec![[w / 2.0, i], [w - i, h - i], [i, h - i]]),
        ShapeKind::Line => vec![open(vec![[i, i], [w - i, h - i]])],
        ShapeKind::Arrow => {
            let (len, head) = (w.hypot(h).max(1.0), (4.0 * width).max(8.0));
            let (ux, uy) = (w / len, h / len);
            let tip = [w - i, h - i];
            let back = [tip[0] - ux * head, tip[1] - uy * head];
            let side = |s: f32| [back[0] - uy * head * 0.4 * s, back[1] + ux * head * 0.4 * s];
            let point = Prim::Polygon { pts: [tip, side(1.0), side(-1.0)].map(turn).to_vec(), fill: line, stroke: None };
            vec![open(vec![[i, i], back]), point]
        }
        ShapeKind::Ink => {
            let point =
                |p: &str| p.split_once(',').and_then(|(x, y)| Some([x.trim().parse::<f32>().ok()? * zoom, y.trim().parse::<f32>().ok()? * zoom]));
            vec![open(shape.text.split(';').filter_map(point).collect())]
        }
        ShapeKind::WordArt | ShapeKind::Equation => Vec::new(),
        ShapeKind::Rectangle | ShapeKind::TextBox | ShapeKind::Icon => closed(vec![[i, i], [w - i, i], [w - i, h - i], [i, h - i]]),
    }
}

/// The text in a shape, one line each, in sheet units.
fn label(shape: &Shape, (w, h): (f32, f32), zoom: f32) -> Vec<Prim> {
    if shape.text.is_empty() || shape.kind == ShapeKind::Ink {
        return Vec::new();
    }
    let size = shape.format.font_size.unwrap_or(10.0) * 96.0 / 72.0;
    let face = Type::new(FONT, size * zoom, shape.format.bold, false);
    let lines = wrap(&shape.text, face, ((w - 8.0) * zoom) as i32);
    let step = size * 1.2;
    let left = shape.kind == ShapeKind::TextBox;
    let top = if left { 4.0 } else { ((h - step * lines.len() as f32) / 2.0).max(2.0) };
    let line = |(i, text): (usize, String)| Prim::Text {
        x: if left { 4.0 } else { w / 2.0 },
        y: top + step * i as f32,
        text,
        size,
        color: [0, 0, 0, 255],
        bold: shape.format.bold,
        align: if left { HAlign::Left } else { HAlign::Center },
        valign: VAlign::Top,
        rotation: 0.0,
    };
    lines.into_iter().enumerate().map(line).collect()
}

fn blit(c: &mut Canvas, r: R, pixels: &[u8]) {
    let seen = c.clipped(r);
    for y in seen.y..seen.bottom() {
        for x in seen.x..seen.right() {
            let at = (((y - r.y) * r.w + x - r.x) * 4) as usize;
            if let Some([red, green, blue, a]) = pixels.get(at..at + 4)
                && *a > 0
            {
                c.dot(x, y, crate::paint::rgb([*red, *green, *blue]), *a);
            }
        }
    }
}

fn text(c: &mut Canvas, origin: (i32, i32), p: &Prim, zoom: f32) {
    let Prim::Text { x, y, text, size, color, bold, align, valign, rotation } = p else { return };
    let face = Type::new(FONT, size * zoom, *bold, false);
    let (ascent, descent) = fonts().line(face);
    let w = fonts().width(face, text);
    let ink = crate::paint::rgb([color[0], color[1], color[2]]);
    let (dx, dy) = (
        match align {
            HAlign::Left => 0,
            HAlign::Center => -w / 2,
            HAlign::Right => -w,
        },
        match valign {
            VAlign::Top => 0,
            VAlign::Middle => -(ascent + descent) / 2,
            VAlign::Bottom => -ascent - descent,
        },
    );
    let (px, py) = (origin.0 as f32 + x * zoom, origin.1 as f32 + y * zoom);
    if rotation.abs() < 0.01 {
        c.write((px.round() as i32 + dx, py.round() as i32 + dy + ascent), text, face, ink);
        return;
    }
    // From the anchor to the middle of the text, along its turned axes.
    let (sin, cos) = f64::from(*rotation).sin_cos();
    let (mx, my) = (f64::from(dx) + f64::from(w) / 2.0, f64::from(dy) + f64::from(ascent + descent) / 2.0);
    c.turned((f64::from(px) + mx * cos - my * sin, f64::from(py) + mx * sin + my * cos), f64::from(*rotation), text, face, ink);
}

#[cfg(test)]
mod tests {
    use super::{Objects, all};
    use crate::canvas::Canvas;
    use crate::grid::Grid;
    use gridcraft_engine::Session;
    use serde_json::json;

    /// How many pixels are not white.
    fn painted(s: &Session, objects: &mut Objects) -> usize {
        let d = s.active().expect("a workbook");
        let mut c = Canvas::new(700, 400);
        c.fill(c.bounds(), 0xffffff);
        let mut g = Grid::new();
        g.fit(d.wb.sheet(0).expect("a sheet"), c.bounds());
        objects.draw(&mut c, &g, &d.wb, 0, None);
        c.px.iter().filter(|p| **p != 0xffffff).count()
    }

    #[test]
    fn charts_and_shapes_are_drawn_and_follow_their_data() {
        let mut s = Session::new();
        s.new_workbook();
        let mut run = |id: &str, p: serde_json::Value| s.execute(id, p).unwrap_or_else(|e| panic!("{id}: {e}"));
        run("range.setValues", json!({"range": "A1", "values": [["Bulan", "Biaya"], ["Jan", 5], ["Feb", 7], ["Mar", 6]]}));
        run("insert.chart", json!({"range": "A1:B4", "type": "column", "title": "Biaya", "at": "C2", "width": 320, "height": 200}));
        let mut objects = Objects::default();
        let before = painted(&s, &mut objects);
        assert!(before > 2000, "{before}");
        s.execute("cell.set", json!({"cell": "B3", "input": "0"})).expect("set");
        assert!(painted(&s, &mut objects) < before, "a column went away");
        for kind in ["rectangle", "roundedRectangle", "ellipse", "triangle", "line", "arrow", "textBox"] {
            let mut s = Session::new();
            s.new_workbook();
            s.execute("insert.shape", json!({"kind": kind, "at": "B2", "width": 90, "height": 60, "text": "Catatan"})).expect("shape");
            assert_eq!(all(s.active().expect("a workbook").wb.sheet(0).expect("a sheet")).len(), 1);
            assert!(painted(&s, &mut Objects::default()) > 50, "{kind}");
        }
    }
}
