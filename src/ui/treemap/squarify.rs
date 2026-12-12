//! The "squarified" treemap layout (Bruls, Huizing, van Wijk 2000).
//!
//! Tiles are kept as close to squares as possible, which makes them easy to
//! compare and to click, while each tile's area stays proportional to its
//! item's size.

/// An axis-aligned rectangle in logical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    /// Creates a rectangle from its top-left corner and size.
    pub fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    /// The rectangle shrunk by the given amount on each side. The size never
    /// becomes negative.
    pub fn inset(self, left: f32, top: f32, right: f32, bottom: f32) -> Self {
        Self {
            x: self.x + left,
            y: self.y + top,
            w: (self.w - left - right).max(0.),
            h: (self.h - top - bottom).max(0.),
        }
    }
}

/// Lays `values` out inside `bounds`.
///
/// `values` must be sorted from largest to smallest and all be positive.
/// Returns one `Rect` per value, in the same order. Degenerate input (no
/// values, zero total or empty bounds) yields zero-sized rectangles.
pub fn squarify(values: &[u64], bounds: Rect) -> Vec<Rect> {
    let total: f64 = values.iter().map(|&v| v as f64).sum();
    if values.is_empty() || total <= 0. || bounds.w <= 0. || bounds.h <= 0. {
        return vec![Rect::new(bounds.x, bounds.y, 0., 0.); values.len()];
    }
    let scale = (bounds.w as f64 * bounds.h as f64) / total;
    let areas: Vec<f64> = values.iter().map(|&v| v as f64 * scale).collect();

    let mut out = Vec::with_capacity(values.len());
    let (mut x, mut y, mut w, mut h) = (
        bounds.x as f64,
        bounds.y as f64,
        bounds.w as f64,
        bounds.h as f64,
    );
    let mut i = 0;
    while i < areas.len() {
        let short = w.min(h);
        // Keep adding items to the current row while doing so does not make
        // its worst aspect ratio any worse.
        let mut j = i;
        let mut row_sum = 0.;
        let mut best = f64::INFINITY;
        while j < areas.len() {
            let sum = row_sum + areas[j];
            let worst = worst_ratio(areas[i], areas[j], sum, short);
            if worst > best {
                break;
            }
            best = worst;
            row_sum = sum;
            j += 1;
        }
        let last_row = j == areas.len();

        if w >= h {
            // Wider than tall: the row becomes a column on the left side.
            let col_w = if last_row { w } else { row_sum / h };
            let mut cy = y;
            for (k, &area) in areas.iter().enumerate().take(j).skip(i) {
                let rh = if k + 1 == j { y + h - cy } else { area / col_w };
                out.push(Rect::new(x as f32, cy as f32, col_w as f32, rh as f32));
                cy += rh;
            }
            x += col_w;
            w -= col_w;
        } else {
            // Taller than wide: the row becomes a strip along the top.
            let row_h = if last_row { h } else { row_sum / w };
            let mut cx = x;
            for (k, &area) in areas.iter().enumerate().take(j).skip(i) {
                let rw = if k + 1 == j { x + w - cx } else { area / row_h };
                out.push(Rect::new(cx as f32, y as f32, rw as f32, row_h as f32));
                cx += rw;
            }
            y += row_h;
            h -= row_h;
        }
        i = j;
    }
    out
}

/// Worst aspect ratio of a row laid along a side of length `short`, where
/// `max` and `min` are the largest and smallest areas in the row and `sum`
/// is their total.
fn worst_ratio(max: f64, min: f64, sum: f64, short: f64) -> f64 {
    let s2 = sum * sum;
    let w2 = short * short;
    (w2 * max / s2).max(s2 / (w2 * min))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn overlap(a: &Rect, b: &Rect) -> bool {
        const EPS: f32 = 0.01;
        a.x + EPS < b.x + b.w
            && b.x + EPS < a.x + a.w
            && a.y + EPS < b.y + b.h
            && b.y + EPS < a.y + a.h
    }

    #[test]
    fn areas_proportional_inside_bounds_no_overlap() {
        let values = [600u64, 600, 400, 400, 200, 200, 100];
        let bounds = Rect::new(10., 20., 600., 400.);
        let rects = squarify(&values, bounds);
        assert_eq!(rects.len(), values.len());

        let total: u64 = values.iter().sum();
        let area = bounds.w * bounds.h;
        for (r, &v) in rects.iter().zip(&values) {
            let expected = area * v as f32 / total as f32;
            assert!((r.w * r.h - expected).abs() < 1.0, "{r:?} vs {expected}");
            assert!(r.x >= bounds.x - 0.01 && r.y >= bounds.y - 0.01);
            assert!(r.x + r.w <= bounds.x + bounds.w + 0.01);
            assert!(r.y + r.h <= bounds.y + bounds.h + 0.01);
        }
        for (i, a) in rects.iter().enumerate() {
            for b in &rects[i + 1..] {
                assert!(!overlap(a, b), "{a:?} overlaps {b:?}");
            }
        }
        let covered: f32 = rects.iter().map(|r| r.w * r.h).sum();
        assert!((covered - area).abs() < 1.0);
    }

    #[test]
    fn rects_are_reasonably_square() {
        let values: Vec<u64> = (1..=30).rev().map(|v| v * 10).collect();
        let rects = squarify(&values, Rect::new(0., 0., 800., 500.));
        let worst = rects
            .iter()
            .map(|r| (r.w / r.h).max(r.h / r.w))
            .fold(0f32, f32::max);
        assert!(worst < 4.0, "worst aspect ratio {worst}");
    }

    #[test]
    fn degenerate_inputs() {
        assert!(squarify(&[], Rect::new(0., 0., 10., 10.)).is_empty());
        let r = squarify(&[5], Rect::new(0., 0., 0., 10.));
        assert_eq!(r[0].w * r[0].h, 0.);
        let one = squarify(&[5], Rect::new(3., 4., 10., 20.));
        assert_eq!(one[0], Rect::new(3., 4., 10., 20.));
    }
}
