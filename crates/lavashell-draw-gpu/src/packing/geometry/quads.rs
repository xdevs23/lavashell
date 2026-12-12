// SPDX-License-Identifier: GPL-3.0-only
use crate::word_space::{narrow_to_f32, rect_edges};
use lavashell_draw::{DrawError, PixelRect, RoundedRectShape};
use std::f64::consts::FRAC_1_SQRT_2;

pub(crate) const INSET_OF_THE_ARC_MIDPOINT_PER_RADIUS: f64 = 1.0 - FRAC_1_SQRT_2;

pub(crate) fn rect_area(rect: PixelRect) -> f64 {
    rect.width() * rect.height()
}

pub(in crate::packing) fn quads_bounds(
    quads: impl IntoIterator<Item = PixelRect>,
) -> Option<PixelRect> {
    quads.into_iter().reduce(PixelRect::union)
}

pub(in crate::packing) fn quads_bounds_f32(
    quads: impl IntoIterator<Item = PixelRect>,
) -> Result<Option<[f32; 4]>, DrawError> {
    quads_bounds(quads)
        .map(|bounds| narrow_to_f32(rect_edges(bounds)))
        .transpose()
}

pub(crate) fn instance_quads(
    quad: PixelRect,
    shape_hole: Option<PixelRect>,
    clip_holes: &[PixelRect],
) -> Vec<PixelRect> {
    let hole = (shape_hole.into_iter().chain(clip_holes.iter().copied()))
        .filter_map(|hole| hole.intersect(quad))
        .max_by(|a, b| rect_area(*a).total_cmp(&rect_area(*b)));
    match hole {
        Some(hole) => edge_quads(quad, hole),
        None => vec![quad],
    }
}

pub(crate) fn covered_hole(inner: &RoundedRectShape) -> Option<PixelRect> {
    let transform = inner.transform();
    if !transform.is_axis_aligned() {
        return None;
    }
    let matrix = transform.matrix();
    let (m0, m3) = (matrix[0], matrix[3]);
    let radii = inner.radii().clockwise_from_top_left();
    let inset = |largest_radius: f64, scale: f64| {
        largest_radius * scale.abs() * INSET_OF_THE_ARC_MIDPOINT_PER_RADIUS + 1.0
    };
    let reach_x = inset(
        radii.iter().map(|radius| radius.x()).fold(0.0, f64::max),
        m0,
    );
    let reach_y = inset(
        radii.iter().map(|radius| radius.y()).fold(0.0, f64::max),
        m3,
    );
    let bounds = inner.bounds();
    let hole = PixelRect::from_edges(
        bounds.min_x() + reach_x,
        bounds.min_y() + reach_y,
        bounds.max_x() - reach_x,
        bounds.max_y() - reach_y,
    );
    Some(hole.ok()?.covered_pixels())
}

pub(crate) fn edge_quads(quad: PixelRect, hole: PixelRect) -> Vec<PixelRect> {
    let (left, right) = ([quad.min_x(), hole.min_x()], [hole.max_x(), quad.max_x()]);
    let (above, below) = ([quad.min_y(), hole.min_y()], [hole.max_y(), quad.max_y()]);
    let (across, beside) = ([quad.min_x(), quad.max_x()], [hole.min_y(), hole.max_y()]);
    [
        (across, above),
        (across, below),
        (left, beside),
        (right, beside),
    ]
    .into_iter()
    .filter_map(|([min_x, max_x], [min_y, max_y])| {
        PixelRect::from_edges(min_x, min_y, max_x, max_y).ok()
    })
    .filter(|edge| !edge.is_empty())
    .collect()
}
