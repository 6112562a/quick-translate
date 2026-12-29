use crate::readings;
use gpui::{Bounds, Path, Pixels, Window, canvas, point, prelude::*, px, rgb};
use lyon::{
    math::{Point, point as xy},
    tessellation::{BuffersBuilder, FillOptions, FillTessellator, FillVertex, VertexBuffers},
};
use std::rc::Rc;

#[derive(Clone, Copy)]
struct Vertex {
    at: Point,
    time: f32,
}
pub struct Stroke {
    triangles: Vec<[Vertex; 3]>,
    pub seconds: f32,
}
pub type Drawing = Rc<Vec<Stroke>>;

fn next(tokens: &mut std::str::SplitWhitespace<'_>) -> Option<Point> {
    Some(xy(
        tokens.next()?.parse().ok()?,
        tokens.next()?.parse().ok()?,
    ))
}

// Convert the absolute SVG commands used by the bundled data into filled triangles once per glyph.
fn stroke(outline: &str, median: &[[f32; 2]]) -> Option<Stroke> {
    let mut shape = lyon::path::Path::builder();
    let mut tokens = outline.split_whitespace();
    while let Some(op) = tokens.next() {
        match op {
            "M" => {
                shape.begin(next(&mut tokens)?);
            }
            "L" => {
                shape.line_to(next(&mut tokens)?);
            }
            "Q" => {
                shape.quadratic_bezier_to(next(&mut tokens)?, next(&mut tokens)?);
            }
            "C" => {
                shape.cubic_bezier_to(next(&mut tokens)?, next(&mut tokens)?, next(&mut tokens)?);
            }
            "Z" => shape.close(),
            _ => return None,
        }
    }
    let mut buf: VertexBuffers<Point, u16> = VertexBuffers::new();
    FillTessellator::new()
        .tessellate_path(
            &shape.build(),
            &FillOptions::default().with_tolerance(0.65),
            &mut BuffersBuilder::new(&mut buf, |v: FillVertex| v.position()),
        )
        .ok()?;
    // Arc length on the supplied centre line determines the order of ink deposition.
    let mut length = 0.;
    let mut segments = Vec::new();
    for pair in median.windows(2) {
        let a = xy(pair[0][0], pair[0][1]);
        let delta = xy(pair[1][0], pair[1][1]) - a;
        let len = delta.length();
        if len > 0. {
            segments.push((a, delta / len, len, length));
            length += len
        }
    }
    let vertices: Vec<_> = buf
        .vertices
        .iter()
        .map(|&at| {
            let mut best = f32::INFINITY;
            let mut distance = 0.;
            for &(a, dir, len, start) in &segments {
                let v = at - a;
                let along = v.dot(dir);
                let clamped = along.clamp(0., len);
                let d = (v - dir * clamped).square_length();
                if d < best {
                    best = d;
                    distance = start
                        + if (start == 0. && along < 0.) || (start + len == length && along > len) {
                            along
                        } else {
                            clamped
                        };
                }
            }
            Vertex { at, time: distance }
        })
        .collect();
    let min = vertices
        .iter()
        .map(|p| p.time)
        .fold(f32::INFINITY, f32::min);
    let max = vertices
        .iter()
        .map(|p| p.time)
        .fold(f32::NEG_INFINITY, f32::max);
    let vertex = |i: u16| {
        let v = vertices[i as usize];
        Vertex {
            time: (v.time - min) / (max - min).max(0.001),
            ..v
        }
    };
    let triangles = buf
        .indices
        .chunks_exact(3)
        .map(|idx| [vertex(idx[0]), vertex(idx[1]), vertex(idx[2])])
        .collect();
    Some(Stroke {
        triangles,
        seconds: (0.28 + length / 1000.).clamp(0.38, 1.15),
    })
}
pub fn load(c: char) -> Option<Drawing> {
    let glyph = readings::glyph(c)?;
    let parts: Vec<_> = glyph
        .strokes
        .iter()
        .zip(&glyph.medians)
        .map(|(o, m)| stroke(o, m))
        .collect::<Option<_>>()?;
    (!parts.is_empty()).then(|| Rc::new(parts))
}

// Clip a triangle against the time front. A cut can produce a quad.
fn reveal(tri: &[Vertex; 3], t: f32, mut emit: impl FnMut([Point; 3])) {
    if t >= 1. {
        emit(tri.map(|v| v.at));
        return;
    }
    let mut prev = tri[2];
    let mut poly = [prev.at; 4];
    let mut n = 0;
    for &v in tri {
        if (v.time <= t) != (prev.time <= t) {
            poly[n] = prev.at + (v.at - prev.at) * ((t - prev.time) / (v.time - prev.time));
            n += 1;
        }
        if v.time <= t {
            poly[n] = v.at;
            n += 1
        }
        prev = v;
    }
    for i in 2..n {
        emit([poly[0], poly[i - 1], poly[i]])
    }
}

fn draw(w: &mut Window, b: Bounds<Pixels>, part: &Stroke, t: f32, color: u32) {
    let side = b.size.width;
    let screen = |at: Point| {
        b.origin
            + point(
                side * (0.04 + 0.92 * at.x / 1024.),
                side * (0.04 + 0.92 * (900. - at.y) / 1024.),
            )
    };
    let mut path = Path::new(b.origin);
    let uv = point(0., 1.);
    let mut painted = false;
    for tri in &part.triangles {
        reveal(tri, t, |[a, b, c]| {
            path.push_triangle((screen(a), screen(b), screen(c)), (uv, uv, uv));
            painted = true;
        })
    }
    if painted {
        w.paint_path(path, rgb(color))
    }
}
pub fn paper(
    ink: Drawing,
    side: f32,
    index: usize,
    progress: f32,
    large: bool,
) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |b, _, w, _| {
            let n = if large { 14 } else { 5 };
            let unit = b.size.width / (n as f32);
            let mid = b.size.width * 0.5;
            for i in 0..n {
                let a = unit * i as f32;
                for (x, y, width, height) in
                    [(a, mid, unit * 0.56, px(1.)), (mid, a, px(1.), unit * 0.56)]
                {
                    w.paint_quad(gpui::fill(
                        Bounds::new(b.origin + point(x, y), gpui::size(width, height)),
                        rgb(0xe2d5c7),
                    ))
                }
            }
            if large {
                for s in ink.iter().skip(index) {
                    draw(w, b, s, 1., 0xe4ebe8)
                }
            }
            for s in ink.iter().take(index) {
                draw(w, b, s, 1., 0x183f3c)
            }
            draw(w, b, &ink[index], progress, 0xd65d31);
        },
    )
    .size(px(side))
}
#[test]
fn sample_glyphs() {
    for c in "一乙学汉语银行我鬱龍你爱中国".chars() {
        let ink = load(c).unwrap_or_else(|| panic!("{c}"));
        assert_eq!(ink.len(), readings::count(c));
        assert!(ink.iter().all(|s| !s.triangles.is_empty()));
    }
}
