//! Hand-drawn brush icons for the Wheel slices. Each icon is data: a few polylines and dots in a
//! unit square (y up). One brush function draws them all, so no image assets and no dependency.

use std::f64::consts::PI;

use objc2::rc::Retained;
use objc2_app_kit::{NSBezierPath, NSColor, NSLineCapStyle};
use objc2_foundation::{NSPoint, NSRect, NSSize};

use crate::formats::Kind;

type Pt = (f64, f64);

/// One stroke of an icon, in unit-square coordinates.
enum Shape {
    /// A brush stroke through these points.
    Line(Vec<Pt>),
    /// A filled dot: centre and radius.
    Dot(Pt, f64),
}

fn line(pts: &[Pt]) -> Shape {
    Shape::Line(pts.to_vec())
}

fn closed(pts: &[Pt]) -> Shape {
    let mut v = pts.to_vec();
    v.push(pts[0]);
    Shape::Line(v)
}

/// Arc of a circle, angles in degrees counter-clockwise from +x. A full turn gives a closed loop.
fn arc(c: Pt, r: f64, from: f64, to: f64) -> Shape {
    let n = 20;
    Shape::Line(
        (0..=n)
            .map(|i| {
                let a = (from + (to - from) * i as f64 / n as f64).to_radians();
                (c.0 + r * a.cos(), c.1 + r * a.sin())
            })
            .collect(),
    )
}

/// A page with a folded top-right corner.
fn page() -> Vec<Shape> {
    vec![
        closed(&[(0.22, 0.06), (0.78, 0.06), (0.78, 0.72), (0.62, 0.90), (0.22, 0.90)]),
        line(&[(0.62, 0.90), (0.62, 0.72), (0.78, 0.72)]),
    ]
}

/// A square frame.
fn frame(x0: f64, y0: f64, x1: f64, y1: f64) -> Shape {
    closed(&[(x0, y0), (x1, y0), (x1, y1), (x0, y1)])
}

fn shapes(kind: Kind) -> Vec<Shape> {
    match kind {
        Kind::Png => vec![
            frame(0.12, 0.12, 0.88, 0.88),
            line(&[(0.14, 0.26), (0.36, 0.50), (0.50, 0.36), (0.62, 0.46), (0.86, 0.26)]),
            frame(0.58, 0.58, 0.84, 0.84),
            line(&[(0.71, 0.58), (0.71, 0.84)]),
            line(&[(0.58, 0.71), (0.84, 0.71)]),
        ],
        Kind::Jpeg => vec![
            frame(0.12, 0.12, 0.88, 0.88),
            line(&[(0.14, 0.26), (0.40, 0.56), (0.56, 0.40), (0.86, 0.26)]),
            Shape::Dot((0.70, 0.70), 0.09),
        ],
        Kind::Docx => {
            let mut v = page();
            v.push(line(&[(0.30, 0.72), (0.38, 0.32), (0.50, 0.58), (0.62, 0.32), (0.70, 0.72)]));
            v
        }
        Kind::Xlsx => vec![
            frame(0.16, 0.18, 0.84, 0.82),
            line(&[(0.40, 0.18), (0.40, 0.82)]),
            line(&[(0.64, 0.18), (0.64, 0.82)]),
            line(&[(0.16, 0.50), (0.84, 0.50)]),
            line(&[(0.67, 0.27), (0.81, 0.41)]),
            line(&[(0.67, 0.41), (0.81, 0.27)]),
        ],
        Kind::Pptx => vec![
            frame(0.12, 0.22, 0.88, 0.78),
            line(&[(0.30, 0.30), (0.30, 0.48)]),
            line(&[(0.50, 0.30), (0.50, 0.62)]),
            line(&[(0.70, 0.30), (0.70, 0.42)]),
            line(&[(0.50, 0.78), (0.50, 0.92)]),
        ],
        Kind::Odt => {
            let mut v = page();
            v.push(arc((0.50, 0.46), 0.15, 0.0, 360.0));
            v
        }
        Kind::Odp => vec![
            frame(0.12, 0.22, 0.88, 0.78),
            arc((0.50, 0.50), 0.18, 0.0, 360.0),
            line(&[(0.50, 0.78), (0.50, 0.92)]),
        ],
        Kind::Pdf => {
            let mut v = page();
            v.push(line(&[(0.36, 0.22), (0.36, 0.66)]));
            v.push(closed(&[(0.36, 0.66), (0.60, 0.58), (0.36, 0.50)]));
            v
        }
        Kind::Txt => {
            let mut v = page();
            v.push(line(&[(0.34, 0.68), (0.66, 0.68)]));
            v.push(line(&[(0.34, 0.54), (0.66, 0.54)]));
            v.push(line(&[(0.34, 0.40), (0.66, 0.40)]));
            v.push(line(&[(0.34, 0.26), (0.52, 0.26)]));
            v
        }
        Kind::Rtf => {
            let mut v = page();
            v.push(line(&[(0.34, 0.25), (0.34, 0.72), (0.52, 0.72), (0.61, 0.62), (0.52, 0.50), (0.34, 0.50)]));
            v.push(line(&[(0.50, 0.50), (0.64, 0.24)]));
            v
        }
        Kind::Html => vec![
            line(&[(0.40, 0.72), (0.22, 0.50), (0.40, 0.28)]),
            line(&[(0.60, 0.72), (0.78, 0.50), (0.60, 0.28)]),
            line(&[(0.56, 0.84), (0.44, 0.16)]),
        ],
        Kind::Md => vec![
            line(&[(0.14, 0.30), (0.14, 0.70), (0.30, 0.50), (0.46, 0.70), (0.46, 0.30)]),
            line(&[(0.66, 0.62), (0.66, 0.36)]),
            line(&[(0.58, 0.44), (0.66, 0.36), (0.74, 0.44)]),
        ],
        Kind::Csv => vec![
            frame(0.16, 0.20, 0.84, 0.80),
            line(&[(0.50, 0.20), (0.50, 0.80)]),
            line(&[(0.16, 0.50), (0.84, 0.50)]),
        ],
        Kind::Json => vec![
            line(&[(0.40, 0.92), (0.33, 0.92), (0.33, 0.60), (0.22, 0.50), (0.33, 0.40), (0.33, 0.08), (0.40, 0.08)]),
            line(&[(0.60, 0.92), (0.67, 0.92), (0.67, 0.60), (0.78, 0.50), (0.67, 0.40), (0.67, 0.08), (0.60, 0.08)]),
            Shape::Dot((0.50, 0.50), 0.04),
        ],
        Kind::Mp3 => vec![
            Shape::Dot((0.36, 0.26), 0.11),
            line(&[(0.46, 0.30), (0.46, 0.86)]),
            line(&[(0.46, 0.86), (0.62, 0.74), (0.68, 0.58)]),
        ],
        Kind::M4a => vec![
            Shape::Dot((0.30, 0.26), 0.10),
            Shape::Dot((0.68, 0.36), 0.10),
            line(&[(0.39, 0.28), (0.39, 0.82), (0.77, 0.90), (0.77, 0.40)]),
            line(&[(0.39, 0.82), (0.77, 0.90)]),
        ],
        Kind::Wav => {
            let heights = [0.35, 0.70, 0.50, 0.90, 0.60, 0.30];
            heights
                .iter()
                .enumerate()
                .map(|(i, h)| {
                    let x = 0.16 + 0.14 * i as f64;
                    line(&[(x, 0.5 - h / 2.0), (x, 0.5 + h / 2.0)])
                })
                .collect()
        }
        Kind::Mp4 => vec![
            frame(0.12, 0.18, 0.88, 0.82),
            closed(&[(0.40, 0.34), (0.40, 0.66), (0.66, 0.50)]),
        ],
        Kind::Mov => {
            let mut v = vec![
                frame(0.14, 0.16, 0.86, 0.84),
                frame(0.26, 0.36, 0.74, 0.64),
            ];
            for x in [0.22, 0.50, 0.78] {
                v.push(Shape::Dot((x, 0.26), 0.05));
                v.push(Shape::Dot((x, 0.74), 0.05));
            }
            v
        }
        Kind::Cutout => vec![
            arc((0.34, 0.26), 0.11, 0.0, 360.0),
            arc((0.66, 0.26), 0.11, 0.0, 360.0),
            line(&[(0.42, 0.34), (0.78, 0.90)]),
            line(&[(0.58, 0.34), (0.22, 0.90)]),
        ],
        // Two pages join into one big page: several pictures become one PDF.
        Kind::MergePdf => vec![
            closed(&[(0.06, 0.30), (0.40, 0.30), (0.40, 0.78), (0.06, 0.78)]),
            closed(&[(0.16, 0.16), (0.46, 0.16), (0.46, 0.66), (0.16, 0.66)]),
            line(&[(0.52, 0.50), (0.64, 0.50)]),
            line(&[(0.58, 0.56), (0.64, 0.50), (0.58, 0.44)]),
            closed(&[(0.70, 0.08), (0.94, 0.08), (0.94, 0.92), (0.70, 0.92)]),
            line(&[(0.76, 0.70), (0.88, 0.70)]),
            line(&[(0.76, 0.54), (0.88, 0.54)]),
            line(&[(0.76, 0.38), (0.88, 0.38)]),
        ],
        Kind::AirDrop => vec![
            Shape::Dot((0.50, 0.36), 0.05),
            arc((0.50, 0.36), 0.20, 40.0, 140.0),
            arc((0.50, 0.36), 0.36, 40.0, 140.0),
            closed(&[(0.38, 0.24), (0.62, 0.24), (0.50, 0.08)]),
        ],
    }
}

/// Draws one pass of the icon: `color` ink, moved by `shift` points.
fn pass(shapes: &[Shape], size: f64, center: NSPoint, shift: (f64, f64), color: &NSColor) {
    color.setStroke();
    color.setFill();
    // Width of a full-strength stroke: about 2.2 pt at 26 pt.
    let base = size * 0.085;
    let to_screen = |(u, v): Pt| (center.x + (u - 0.5) * size + shift.0, center.y + (v - 0.5) * size + shift.1);
    for (seed, shape) in shapes.iter().enumerate() {
        match shape {
            Shape::Dot((u, v), r) => {
                let (x, y) = to_screen((*u, *v));
                let rr = r * size;
                NSBezierPath::bezierPathWithOvalInRect(NSRect::new(
                    NSPoint::new(x - rr, y - rr),
                    NSSize::new(rr * 2.0, rr * 2.0),
                ))
                .fill();
            }
            Shape::Line(pts) => brush(pts, seed, size, &to_screen, base),
        }
    }
}

/// The brush: each segment is cut into short pieces whose width swells in the middle and tapers
/// at both ends. A small wobble, a fixed function of the point index, keeps it hand-made but still.
fn brush(pts: &[Pt], seed: usize, size: f64, to_screen: &impl Fn(Pt) -> (f64, f64), base: f64) {
    const SUB: usize = 3;
    let wob = size * 0.012;
    let ink: Vec<(f64, f64)> = pts
        .iter()
        .enumerate()
        .map(|(i, &p)| {
            let (x, y) = to_screen(p);
            let k = (seed * 7 + i) as f64;
            (x + wob * (k * 1.9).sin(), y + wob * (k * 2.7).cos())
        })
        .collect();
    let segs = ink.len() - 1;
    let total = (segs * SUB) as f64;
    for s in 0..segs {
        let (a, b) = (ink[s], ink[s + 1]);
        for j in 0..SUB {
            let lerp = |t: f64| (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
            let (t0, t1) = (j as f64 / SUB as f64, (j + 1) as f64 / SUB as f64);
            let mid = ((s * SUB + j) as f64 + 0.5) / total;
            let width = base * (0.3 + 0.7 * (PI * mid).sin());
            let (p, q) = (lerp(t0), lerp(t1));
            let path = NSBezierPath::bezierPath();
            path.moveToPoint(NSPoint::new(p.0, p.1));
            path.lineToPoint(NSPoint::new(q.0, q.1));
            path.setLineWidth(width);
            path.setLineCapStyle(NSLineCapStyle::Round);
            path.stroke();
        }
    }
}

/// The page-size choices of the ring beside a PDF slice. ORIGINAL is the picture's own frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Original,
    A4,
    A5,
    A6,
}

fn page_shapes(page: Page) -> Vec<Shape> {
    match page {
        Page::Original => vec![
            frame(0.06, 0.22, 0.94, 0.78),
            Shape::Dot((0.30, 0.61), 0.08),
            line(&[(0.12, 0.30), (0.38, 0.52), (0.55, 0.38), (0.70, 0.48), (0.88, 0.30)]),
        ],
        Page::A4 => vec![frame(0.22, 0.05, 0.78, 0.95), line(&[(0.34, 0.74), (0.66, 0.74)]), line(&[(0.34, 0.60), (0.66, 0.60)])],
        Page::A5 => vec![frame(0.30, 0.15, 0.70, 0.85), line(&[(0.40, 0.62), (0.60, 0.62)])],
        Page::A6 => vec![frame(0.36, 0.25, 0.64, 0.75)],
    }
}

/// Draws the icon for `kind` centred on `center`, `size` points square. White ink on a soft dark shadow.
pub fn draw(kind: Kind, center: NSPoint, size: f64) {
    let shapes = shapes(kind);
    pass(&shapes, size, center, (size * 0.025, -size * 0.035), &NSColor::colorWithSRGBRed_green_blue_alpha(0.0, 0.0, 0.0, 0.45));
    pass(&shapes, size, center, (0.0, 0.0), &NSColor::whiteColor());
}

/// Draws the icon for `kind` in one solid colour `rgb` (0 to 1 each), no shadow: for the pale MERGE PDF slice.
pub fn draw_ink(kind: Kind, center: NSPoint, size: f64, rgb: (f64, f64, f64)) {
    pass(&shapes(kind), size, center, (0.0, 0.0), &ink(rgb));
}

/// Draws a page-size icon in colour `rgb`, no shadow: for the ring items.
pub fn draw_page(page: Page, center: NSPoint, size: f64, rgb: (f64, f64, f64)) {
    pass(&page_shapes(page), size, center, (0.0, 0.0), &ink(rgb));
}

fn ink(rgb: (f64, f64, f64)) -> Retained<NSColor> {
    NSColor::colorWithSRGBRed_green_blue_alpha(rgb.0, rgb.1, rgb.2, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_has_strokes() {
        let kinds = [
            Kind::Png, Kind::Jpeg, Kind::Docx, Kind::Xlsx, Kind::Pptx, Kind::Odt, Kind::Odp, Kind::Pdf,
            Kind::Txt, Kind::Rtf, Kind::Html, Kind::Md, Kind::Csv, Kind::Json, Kind::Mp3, Kind::M4a,
            Kind::Wav, Kind::Mp4, Kind::Mov, Kind::Cutout, Kind::AirDrop,
        ];
        for kind in kinds {
            assert!(!shapes(kind).is_empty(), "{kind:?} has no icon");
        }
    }
}
