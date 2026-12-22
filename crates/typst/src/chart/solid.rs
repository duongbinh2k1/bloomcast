//! 3-D charts as an oblique projection, the way Office draws them with
//! right-angled axes: a box's front face as it is, its depth along one
//! slanted vector, the faces seen from above and the side shaded darker.

use super::canvas::{Canvas, Pen, Rect, straight};
use super::read::Depth;
use super::shade;
use crate::drawingml::Paint;

/// The vector `length` deep into a chart seen as `view` says: right when
/// it turns left of the viewer, up when it tilts towards them.
pub(super) fn vector(view: &Depth, length: f64) -> (f64, f64) {
    (
        length * view.turn.to_radians().sin(),
        -length * view.tilt.to_radians().sin(),
    )
}

/// Boxes with front faces `boxes`, `depth` deep, drawn back to front: a
/// box further along the depth vector is hidden by the ones before it.
pub(super) fn boxes(
    canvas: &mut Canvas,
    mut boxes: Vec<(Rect, Option<Paint>, Option<Pen>)>,
    depth: (f64, f64),
) {
    let (dx, dy) = depth;
    let key = |r: &Rect| (r.x + r.w / 2.0) * dx + (r.y + r.h / 2.0) * dy;
    boxes.sort_by(|a, b| key(&a.0).total_cmp(&key(&b.0)));
    // A zero value has no box to show.
    for (r, fill, stroke) in boxes.into_iter().filter(|b| b.0.w > 0.0 && b.0.h > 0.0) {
        // The face seen above (or below) and the one seen beside.
        let y = if dy <= 0.0 { r.y } else { r.y + r.h };
        let x = if dx >= 0.0 { r.x + r.w } else { r.x };
        let top = [
            (r.x, y),
            (r.x + r.w, y),
            (r.x + r.w + dx, y + dy),
            (r.x + dx, y + dy),
        ];
        let side = [
            (x, r.y),
            (x, r.y + r.h),
            (x + dx, r.y + r.h + dy),
            (x + dx, r.y + dy),
        ];
        canvas.curve(&straight(&top, true), shade(fill, 0.85), stroke);
        canvas.curve(&straight(&side, true), shade(fill, 0.7), stroke);
        canvas.rect(r, fill, stroke);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::drawingml::Rgb;

    #[test]
    fn boxes_are_drawn_back_to_front() {
        let paint = Some(Paint::solid(Rgb(0x44, 0x72, 0xC4)));
        let column = |x: f64| {
            (
                Rect {
                    x,
                    y: 10.0,
                    w: 10.0,
                    h: 50.0,
                },
                paint,
                None,
            )
        };
        let mut canvas = Canvas::default();
        // Seen from the left and above: the right column's front face
        // hides the left one's side, so it comes last.
        boxes(&mut canvas, vec![column(40.0), column(0.0)], (6.0, -4.0));
        let first = canvas.out.find("dx: 0pt").unwrap();
        let second = canvas.out.find("dx: 40pt").unwrap();
        assert!(first < second, "{}", canvas.out);
        assert_eq!(canvas.out.matches("curve(").count(), 4);
    }

    #[test]
    fn the_view_sets_the_depth_vector() {
        let view = Depth {
            tilt: 30.0,
            turn: 90.0,
            depth: 1.0,
        };
        let (dx, dy) = vector(&view, 10.0);
        assert!((dx - 10.0).abs() < 1e-9 && (dy + 5.0).abs() < 1e-9);
    }
}
