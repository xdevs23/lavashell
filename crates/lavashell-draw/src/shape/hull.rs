// SPDX-License-Identifier: GPL-3.0-only
use crate::DrawError;
use crate::geometry::{AffineTransform, PixelRect};
use crate::path::FlatSegment;
use std::f64::consts::FRAC_1_SQRT_2;

pub(super) fn convex_hull_of_segments(segments: &[FlatSegment]) -> Option<Box<[[f64; 2]]>> {
    if segments.is_empty() {
        return None;
    }
    let mut points = Vec::with_capacity(segments.len() * 2);
    for segment in segments {
        points.push(segment.start());
        points.push(segment.end());
    }
    points.sort_by(|a, b| a[0].total_cmp(&b[0]).then_with(|| a[1].total_cmp(&b[1])));
    points.dedup();
    if points.len() <= 2 {
        return Some(points.into_boxed_slice());
    }
    let mut lower: Vec<[f64; 2]> = Vec::with_capacity(points.len());
    for &point in &points {
        while lower.len() >= 2 {
            let area = cross(lower[lower.len() - 2], lower[lower.len() - 1], point);
            if !area.is_finite() {
                return None;
            }
            if area <= 0.0 {
                lower.truncate(lower.len() - 1);
            } else {
                break;
            }
        }
        lower.push(point);
    }
    let mut upper: Vec<[f64; 2]> = Vec::with_capacity(points.len());
    for &point in points.iter().rev() {
        while upper.len() >= 2 {
            let area = cross(upper[upper.len() - 2], upper[upper.len() - 1], point);
            if !area.is_finite() {
                return None;
            }
            if area <= 0.0 {
                upper.truncate(upper.len() - 1);
            } else {
                break;
            }
        }
        upper.push(point);
    }
    lower.truncate(lower.len() - 1);
    upper.truncate(upper.len() - 1);
    lower.extend(upper);
    Some(lower.into_boxed_slice())
}

pub(super) fn hull_transformed_bounds(
    hull: &[[f64; 2]],
    local_bounds: PixelRect,
    min_segment_span: f64,
    to_device: AffineTransform,
) -> Result<Option<PixelRect>, DrawError> {
    if hull.is_empty() {
        return Ok(None);
    }
    let [a, b, c, d, tx, ty] = to_device.matrix();
    let max_abs_x = local_bounds.min_x().abs().max(local_bounds.max_x().abs());
    let max_abs_y = local_bounds.min_y().abs().max(local_bounds.max_y().abs());
    let max_mag = (a.abs() * max_abs_x + c.abs() * max_abs_y + tx.abs())
        .max(b.abs() * max_abs_x + d.abs() * max_abs_y + ty.abs());
    let det = (a * d - b * c).abs();
    let stretch = to_device.largest_stretch_bound();
    let min_scale = if stretch > 0.0 && stretch.is_finite() {
        det / stretch
    } else {
        0.0
    };
    let min_transformed_span = min_scale * min_segment_span * FRAC_1_SQRT_2;
    if !max_mag.is_finite() || min_transformed_span <= 4.0 * max_mag * f64::EPSILON {
        return Ok(None);
    }
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for &[x, y] in hull {
        let (dx, dy) = to_device.apply(x, y);
        min_x = min_x.min(dx);
        min_y = min_y.min(dy);
        max_x = max_x.max(dx);
        max_y = max_y.max(dy);
    }
    PixelRect::from_edges(min_x, min_y, max_x, max_y).map(Some)
}

fn cross(origin: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    (a[0] - origin[0]) * (b[1] - origin[1]) - (a[1] - origin[1]) * (b[0] - origin[0])
}

#[cfg(test)]
mod tests;
