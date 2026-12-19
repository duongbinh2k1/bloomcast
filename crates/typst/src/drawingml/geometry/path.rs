//! A geometry path as Typst `curve` elements: points from guides, scaled
//! from the path's coordinate space to the shape's, and arcs as cubic
//! Béziers.

use std::f64::consts::{FRAC_PI_2, PI};

use super::guide::Guides;
use super::{Command, PathDef};
use crate::markup::pt;

/// 60,000ths of a degree in a radian.
const ANGLE_UNITS: f64 = 60_000.0 * 180.0 / PI;
/// Largest coordinate written, in points (about 35 m).
const MAX_COORDINATE: f64 = 100_000.0;

/// The path's `curve.*` elements for a `w` × `h` points shape.
pub(super) fn elements(path: &PathDef, guides: &Guides, w: f64, h: f64) -> Vec<String> {
    let sx = path.w.map_or(1.0, |pw| w / pw);
    let sy = path.h.map_or(1.0, |ph| h / ph);
    let at = |x: &str, y: &str| (guides.arg(x), guides.arg(y));
    // Far outside any page: a file's own guides may compute anything.
    let clamp = |v: f64| v.clamp(-MAX_COORDINATE, MAX_COORDINATE);
    let point = |(x, y): (f64, f64)| format!("({}, {})", pt(clamp(x * sx)), pt(clamp(y * sy)));
    let mut out = Vec::new();
    // The pen, in the path's own coordinates (arcs start from it).
    let mut pen = (0.0, 0.0);
    let mut start = (0.0, 0.0);
    for command in &path.commands {
        match command {
            Command::Move([x, y]) => {
                pen = at(x, y);
                start = pen;
                out.push(format!("curve.move({})", point(pen)));
            }
            Command::Line([x, y]) => {
                pen = at(x, y);
                out.push(format!("curve.line({})", point(pen)));
            }
            Command::Arc([wr, hr, st, sw]) => {
                let (rx, ry) = (guides.arg(wr), guides.arg(hr));
                let (st, sw) = (guides.arg(st), guides.arg(sw));
                for [c1, c2, end] in arc(pen, rx, ry, st, sw) {
                    out.push(format!(
                        "curve.cubic({}, {}, {})",
                        point(c1),
                        point(c2),
                        point(end)
                    ));
                    pen = end;
                }
            }
            Command::Quad([x1, y1, x2, y2]) => {
                let (c, end) = (at(x1, y1), at(x2, y2));
                out.push(format!("curve.quad({}, {})", point(c), point(end)));
                pen = end;
            }
            Command::Cubic([x1, y1, x2, y2, x3, y3]) => {
                let (c1, c2, end) = (at(x1, y1), at(x2, y2), at(x3, y3));
                out.push(format!(
                    "curve.cubic({}, {}, {})",
                    point(c1),
                    point(c2),
                    point(end)
                ));
                pen = end;
            }
            Command::Close => {
                out.push("curve.close(mode: \"straight\")".to_string());
                pen = start;
            }
        }
    }
    // A path that only moves draws nothing.
    if out.iter().all(|e| e.starts_with("curve.move")) {
        out.clear();
    }
    out
}

/// An `arcTo` from `pen` as cubic Bézier segments `[c1, c2, end]`: an arc
/// of the ellipse with radii `rx`, `ry` on which `pen` lies at angle `st`,
/// swept by `sw` (60,000ths of a degree, clockwise on the page). The
/// angles are the ones seen on the page, turned into the ellipse's own
/// parameter, as Office draws them.
fn arc(pen: (f64, f64), rx: f64, ry: f64, st: f64, sw: f64) -> Vec<[(f64, f64); 3]> {
    if rx <= 0.0 || ry <= 0.0 || sw == 0.0 {
        return Vec::new();
    }
    let parameter = |angle: f64| {
        let a = angle / ANGLE_UNITS;
        (rx * a.sin()).atan2(ry * a.cos())
    };
    let t0 = parameter(st);
    let mut sweep = parameter(st + sw) - t0;
    // Keep the sweep's direction, and a whole turn whole.
    let whole = sw.abs() / ANGLE_UNITS >= 2.0 * PI - 1e-9;
    if whole {
        sweep = 2.0 * PI * sw.signum();
    } else if sw > 0.0 && sweep <= 0.0 {
        sweep += 2.0 * PI;
    } else if sw < 0.0 && sweep >= 0.0 {
        sweep -= 2.0 * PI;
    }
    let (cx, cy) = (pen.0 - rx * t0.cos(), pen.1 - ry * t0.sin());
    let at = |t: f64| (cx + rx * t.cos(), cy + ry * t.sin());
    let tangent = |t: f64| (-rx * t.sin(), ry * t.cos());
    let segments = (sweep.abs() / FRAC_PI_2).ceil().max(1.0) as usize;
    let step = sweep / segments as f64;
    let k = 4.0 / 3.0 * (step / 4.0).tan();
    (0..segments)
        .map(|i| {
            let (a, b) = (t0 + step * i as f64, t0 + step * (i + 1) as f64);
            let (pa, pb) = (at(a), at(b));
            let (da, db) = (tangent(a), tangent(b));
            [
                (pa.0 + k * da.0, pa.1 + k * da.1),
                (pb.0 - k * db.0, pb.1 - k * db.1),
                pb,
            ]
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: (f64, f64), b: (f64, f64)) -> bool {
        (a.0 - b.0).abs() < 1e-6 && (a.1 - b.1).abs() < 1e-6
    }

    #[test]
    fn a_quarter_arc_ends_where_the_ellipse_does() {
        // From the right end of a 10 × 5 ellipse centred at 0, a quarter
        // turn clockwise (downwards on the page) ends at its bottom.
        let segments = arc((10.0, 0.0), 10.0, 5.0, 0.0, 5_400_000.0);
        assert_eq!(segments.len(), 1);
        assert!(close(segments[0][2], (0.0, 5.0)), "{segments:?}");
        // Anticlockwise: its top.
        let back = arc((10.0, 0.0), 10.0, 5.0, 0.0, -5_400_000.0);
        assert!(close(back[0][2], (0.0, -5.0)), "{back:?}");
    }

    #[test]
    fn a_whole_turn_comes_back_to_its_start_in_four_pieces() {
        let segments = arc((10.0, 0.0), 10.0, 10.0, 0.0, 21_600_000.0);
        assert_eq!(segments.len(), 4);
        assert!(close(segments[3][2], (10.0, 0.0)));
    }

    #[test]
    fn page_angles_on_a_flat_ellipse_are_turned_into_its_parameter() {
        // 45° on the page of a 20 × 10 ellipse is where y = x on it.
        let segments = arc((20.0, 0.0), 20.0, 10.0, 0.0, 2_700_000.0);
        let (x, y) = segments.last().unwrap()[2];
        let (dx, dy) = (x, y); // centre at 0
        assert!((dx - dy).abs() < 1e-6, "{dx} {dy}");
    }

    #[test]
    fn coordinates_from_wild_guides_stay_on_a_scale_typst_reads() {
        let path = PathDef {
            commands: vec![
                Command::Move(["0".into(), "0".into()]),
                Command::Line(["1e300".into(), "-1e300".into()]),
            ],
            ..PathDef::default()
        };
        let out = elements(&path, &Guides::new(10.0, 10.0), 10.0, 10.0);
        assert_eq!(out[1], "curve.line((100000pt, -100000pt))");
    }

    #[test]
    fn degenerate_arcs_draw_nothing() {
        assert!(arc((0.0, 0.0), 0.0, 5.0, 0.0, 100.0).is_empty());
        assert!(arc((0.0, 0.0), 5.0, 5.0, 0.0, 0.0).is_empty());
    }
}
