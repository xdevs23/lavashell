// SPDX-License-Identifier: GPL-3.0-only
use super::geometry::AxisRrectGeometry;
use super::split::{fragment_quad_count, trim_outside};
use crate::WorkingSpace;
use lavashell_draw::{
    BlendMode, Brush, DrawError, GradientExtend, GradientKind, GradientSpec, GradientStop, Paint,
    PixelRect, PrimitiveOp, PrimitivePaint, RAMP_SAMPLES, UnitInterval, WorkingColor,
};
use lavashell_draw_shaders::records::Words;
use lavashell_draw_shaders::shader_codes::{ShaderCode, ShapeKind};
use std::f64::consts::{FRAC_1_SQRT_2, PI};

const SRGB_LINEAR_SLOPE: f64 = 12.92;
const SRGB_HALF_LSB: f64 = 0.5 / 255.0;
const STRAIGHT_EDGE_PEAK_D_UNCOVERED: f64 = 1.0 / 16.0;
const SIMILARITY_TOLERANCE: f64 = 16.0 * f64::EPSILON;
const FRAGMENT_QUAD_PIXELS: f64 = 4.0;
const MIN_ABSOLUTE_QUAD_SAVING: f64 = 16.0;
const MIN_RELATIVE_QUAD_SAVING: f64 = 1.0 / 256.0;

#[derive(Clone, Copy)]
struct StraightClip {
    bounds: [f64; 4],
    partial_edge: bool,
}

#[derive(Clone, Copy)]
pub(super) struct LocalRadialDisk {
    center: [f64; 2],
    radius: f64,
    geometry: AxisRrectGeometry,
    straight_clip: Option<StraightClip>,
}

impl LocalRadialDisk {
    fn from_center_radius(
        cx: f64,
        cy: f64,
        radius: f64,
        straight_clip: Option<StraightClip>,
    ) -> Self {
        Self {
            center: [cx, cy],
            radius,
            geometry: AxisRrectGeometry {
                bounds: [cx - radius, cy - radius, cx + radius, cy + radius],
                corners: [[radius, radius]; 4],
            },
            straight_clip,
        }
    }

    pub(super) fn rect_shape_words(self, packed_at: u32) -> Words {
        let full_pixel = !self.straight_clip.is_some_and(|clip| clip.partial_edge);
        [ShapeKind::Rect.code(), packed_at, u32::from(full_pixel), 0]
    }
}

fn corner_spandrel_distance(
    [rx, ry]: [f64; 2],
    [cx, cy]: [f64; 2],
    low_x: bool,
    low_y: bool,
    gx: f64,
    gy: f64,
) -> f64 {
    let ug = if low_x { cx - gx } else { gx - cx };
    let vg = if low_y { cy - gy } else { gy - cy };
    if (rx - ry).abs() <= SIMILARITY_TOLERANCE * rx.max(ry) {
        let r = rx.min(ry);
        match (ug >= 0.0, vg >= 0.0) {
            (true, true) => (r - ug.hypot(vg)).max(0.0),
            (false, true) => ug.hypot(r - vg),
            (true, false) => (r - ug).hypot(vg),
            (false, false) => (r - ug).hypot(vg).min(ug.hypot(r - vg)),
        }
    } else if ug >= 0.0 && vg >= 0.0 {
        (rx.min(ry) * (1.0 - (ug / rx).hypot(vg / ry))).max(0.0)
    } else {
        (-ug).max(0.0).hypot((-vg).max(0.0))
    }
}

fn shape_disk_clearance(
    shape: &AxisRrectGeometry,
    gx: f64,
    gy: f64,
    r_grad: f64,
    tol: f64,
) -> Option<(f64, [bool; 4])> {
    let [bx0, by0, bx1, by1] = shape.bounds;
    let corners = [
        (
            shape.corners[0],
            [bx0 + shape.corners[0][0], by0 + shape.corners[0][1]],
            true,
            true,
        ),
        (
            shape.corners[1],
            [bx1 - shape.corners[1][0], by0 + shape.corners[1][1]],
            false,
            true,
        ),
        (
            shape.corners[2],
            [bx1 - shape.corners[2][0], by1 - shape.corners[2][1]],
            false,
            false,
        ),
        (
            shape.corners[3],
            [bx0 + shape.corners[3][0], by1 - shape.corners[3][1]],
            true,
            false,
        ),
    ];
    let min_allowed = r_grad - tol;
    let mut clearance = f64::INFINITY;
    for (radii, center, low_x, low_y) in corners {
        if radii[0] <= 0.0 || radii[1] <= 0.0 {
            continue;
        }
        let distance = corner_spandrel_distance(radii, center, low_x, low_y, gx, gy);
        if distance < min_allowed {
            return None;
        }
        clearance = clearance.min(distance);
    }
    let edge_distances = [gx - bx0, gy - by0, bx1 - gx, by1 - gy];
    let mut edge_cuts = [false; 4];
    for (index, distance) in edge_distances.into_iter().enumerate() {
        if distance < min_allowed {
            edge_cuts[index] = true;
        } else {
            clearance = clearance.min(distance);
        }
    }
    (clearance.is_finite() && clearance > 0.0).then_some((clearance, edge_cuts))
}

fn alpha_at(stops: &[GradientStop], t: f64) -> f64 {
    let passed = stops.partition_point(|stop| stop.position().get() <= t);
    match (
        passed.checked_sub(1).and_then(|i| stops.get(i)),
        stops.get(passed),
    ) {
        (Some(before), Some(after)) => {
            let span = after.position().get() - before.position().get();
            if span <= 0.0 {
                before.color().alpha().get()
            } else {
                let fraction = ((t - before.position().get()) / span).clamp(0.0, 1.0);
                let a0 = before.color().alpha().get();
                let a1 = after.color().alpha().get();
                a0 + (a1 - a0) * fraction
            }
        }
        (Some(last), None) => last.color().alpha().get(),
        (None, Some(first)) => first.color().alpha().get(),
        (None, None) => 0.0,
    }
}

fn max_channel_factor(color: WorkingColor) -> f64 {
    if color.rgb().to_clamped_srgb_linear().is_some() {
        1.0
    } else {
        color
            .rgb()
            .channels()
            .into_iter()
            .map(f64::abs)
            .fold(1.0, f64::max)
    }
}

fn boundary_error_invisible(
    spec: &GradientSpec,
    group_opacity: f64,
    r_grad: f64,
    r_inscribed: f64,
    working_space: WorkingSpace,
) -> bool {
    let stops: Vec<GradientStop> = spec.stops().iter().collect();
    let Some(&last) = stops.last() else {
        return false;
    };
    if spec.extend() == GradientExtend::Clamp && last.color().alpha() != UnitInterval::ZERO {
        return false;
    }
    let f32_margin = 8.0 * f64::from(f32::EPSILON) * r_grad;
    if r_inscribed - FRAC_1_SQRT_2 > r_grad + f32_margin {
        return true;
    }
    if working_space != WorkingSpace::LinearSrgb || last.color().alpha() != UnitInterval::ZERO {
        return false;
    }
    let t_edge = ((r_inscribed - FRAC_1_SQRT_2) / r_grad).max(0.0);
    let t_penultimate = f64::from(RAMP_SAMPLES - 2) / f64::from(RAMP_SAMPLES - 1);
    let ramp_tail_alpha = alpha_at(&stops, t_penultimate);
    let ramp_tail_slope = ramp_tail_alpha * f64::from(RAMP_SAMPLES - 1);

    let has_interior_nonzero_stop = stops.iter().any(|stop| {
        let pos = stop.position().get();
        pos > t_edge && pos < 1.0 && stop.color().alpha() != UnitInterval::ZERO
    });
    let max_channel = stops
        .iter()
        .filter(|stop| stop.position().get() >= t_edge.min(t_penultimate))
        .map(|stop| max_channel_factor(stop.color()))
        .fold(1.0, f64::max);

    let max_linear_error = if has_interior_nonzero_stop {
        let max_alpha = stops
            .iter()
            .filter(|stop| stop.position().get() >= t_edge)
            .map(|stop| stop.color().alpha().get())
            .fold(alpha_at(&stops, t_edge), f64::max);
        max_alpha * group_opacity * max_channel * 0.5
    } else {
        let passed = stops.partition_point(|stop| stop.position().get() <= t_edge);
        let prev = passed.checked_sub(1).and_then(|i| stops.get(i));
        let next = stops.get(passed);
        let (analytic_slope, segment_channel) = match (prev, next) {
            (Some(before), Some(after)) if before.color().alpha() != UnitInterval::ZERO => {
                let span = after.position().get() - before.position().get();
                if span <= 0.0 {
                    return false;
                }
                let channel =
                    max_channel_factor(before.color()).max(max_channel_factor(after.color()));
                (before.color().alpha().get() / span, channel)
            }
            _ => (0.0, 1.0),
        };
        let slope = analytic_slope.max(ramp_tail_slope);
        let channel = max_channel.max(segment_channel);
        let overhang = (r_grad - r_inscribed).max(0.0);
        let peak_d_uncovered =
            STRAIGHT_EDGE_PEAK_D_UNCOVERED + FRAC_1_SQRT_2 / (8.0 * r_inscribed) + overhang;
        (slope * group_opacity * channel / r_grad) * peak_d_uncovered
    };
    SRGB_LINEAR_SLOPE * max_linear_error <= SRGB_HALF_LSB
}

pub(super) fn zero_edge_radial_disk(
    op: &PrimitiveOp,
    geometry: &AxisRrectGeometry,
    narrowed: &AxisRrectGeometry,
    working_space: WorkingSpace,
) -> Option<LocalRadialDisk> {
    if op.blend() != BlendMode::SrcOver {
        return None;
    }
    let PrimitivePaint::Brushed(Paint {
        brush: Brush::Gradient(spec),
        ..
    }) = op.paint()
    else {
        return None;
    };
    let GradientKind::Radial { center, radius } = spec.kind() else {
        return None;
    };
    if !matches!(spec.extend(), GradientExtend::Clamp | GradientExtend::Decal) {
        return None;
    }
    let [m0, m1, m2, m3, m4, m5] = op.paint_from_local().matrix();
    let col0_sq = m0 * m0 + m1 * m1;
    let col1_sq = m2 * m2 + m3 * m3;
    let dot = m0 * m2 + m1 * m3;
    let scale_sq = col0_sq.max(col1_sq);
    if !scale_sq.is_normal()
        || (col0_sq - col1_sq).abs() > SIMILARITY_TOLERANCE * scale_sq
        || dot.abs() > SIMILARITY_TOLERANCE * scale_sq
    {
        return None;
    }
    let scale = col0_sq.sqrt();
    let r_grad = radius.get() / scale;
    let det = m0 * m3 - m1 * m2;
    if !(r_grad.is_finite() && r_grad > 0.0 && det.is_normal()) {
        return None;
    }
    let dx = center.x() - m4;
    let dy = center.y() - m5;
    let gx = (m3 * dx - m2 * dy) / det;
    let gy = (-m1 * dx + m0 * dy) / det;
    if !(gx.is_finite() && gy.is_finite()) {
        return None;
    }
    let tol_f64 = SIMILARITY_TOLERANCE * r_grad;
    let max_coord = narrowed
        .bounds
        .iter()
        .map(|edge| edge.abs())
        .fold(r_grad, f64::max);
    let tol_f32 = 8.0 * f64::from(f32::EPSILON) * max_coord;
    let (geo_clearance, geo_cuts) = shape_disk_clearance(geometry, gx, gy, r_grad, tol_f64)?;
    let (narrowed_clearance, narrowed_cuts) =
        shape_disk_clearance(narrowed, gx, gy, r_grad, tol_f32)?;
    let edge_cuts = [
        geo_cuts[0] || narrowed_cuts[0],
        geo_cuts[1] || narrowed_cuts[1],
        geo_cuts[2] || narrowed_cuts[2],
        geo_cuts[3] || narrowed_cuts[3],
    ];
    let straight_clip = edge_cuts.iter().any(|&cuts| cuts).then(|| {
        let partial_edge = edge_cuts
            .iter()
            .zip(narrowed.bounds)
            .any(|(&cuts, edge)| cuts && edge.fract() != 0.0);
        StraightClip {
            bounds: narrowed.bounds,
            partial_edge,
        }
    });
    let r_inscribed = geo_clearance.min(narrowed_clearance);
    let disk = LocalRadialDisk::from_center_radius(gx, gy, r_grad, straight_clip);
    let group_opacity = op.group_opacity().map_or(1.0, UnitInterval::get);
    boundary_error_invisible(spec, group_opacity, r_grad, r_inscribed, working_space)
        .then_some(disk)
}

fn push_merged_band(bands: &mut Vec<PixelRect>, tight: PixelRect) {
    if let Some(previous) = bands.last_mut()
        && previous.max_y().total_cmp(&tight.min_y()).is_eq()
    {
        let merged = previous.union(tight);
        if fragment_quad_count(merged)
            <= fragment_quad_count(*previous) + fragment_quad_count(tight)
        {
            *previous = merged;
            return;
        }
    }
    bands.push(tight);
}

fn subdivide_monotonic_band(
    geometry: &AxisRrectGeometry,
    band: PixelRect,
    min_saved_quads: f64,
    out: &mut Vec<PixelRect>,
) -> Result<(), DrawError> {
    let mid_y = f64::midpoint(band.min_y(), band.max_y()).round();
    if mid_y > band.min_y() && mid_y < band.max_y() {
        let top_raw = PixelRect::from_edges(band.min_x(), band.min_y(), band.max_x(), mid_y)?;
        let bottom_raw = PixelRect::from_edges(band.min_x(), mid_y, band.max_x(), band.max_y())?;
        let top = trim_outside(geometry, top_raw)?;
        let bottom = trim_outside(geometry, bottom_raw)?;
        let split_quads =
            top.map_or(0.0, fragment_quad_count) + bottom.map_or(0.0, fragment_quad_count);
        if fragment_quad_count(band) - split_quads >= min_saved_quads {
            if let Some(top) = top {
                subdivide_monotonic_band(geometry, top, min_saved_quads, out)?;
            }
            if let Some(bottom) = bottom {
                subdivide_monotonic_band(geometry, bottom, min_saved_quads, out)?;
            }
            return Ok(());
        }
    }
    push_merged_band(out, band);
    Ok(())
}

pub(super) fn cover_disk_with_rects(
    disk: LocalRadialDisk,
    quads: &[PixelRect],
) -> Result<Vec<PixelRect>, DrawError> {
    let disk_quads = (PI * disk.radius * disk.radius) / FRAGMENT_QUAD_PIXELS;
    let min_saved_quads = (disk_quads * MIN_RELATIVE_QUAD_SAVING).max(MIN_ABSOLUTE_QUAD_SAVING);
    let equator = disk.center[1].round();

    let clip_rect = match disk.straight_clip {
        Some(clip) => Some(PixelRect::from_edges(
            clip.bounds[0].floor(),
            clip.bounds[1].floor(),
            clip.bounds[2].ceil(),
            clip.bounds[3].ceil(),
        )?),
        None => None,
    };

    let mut covered = Vec::new();
    for &quad in quads {
        let quad = match clip_rect {
            Some(rect) => match quad.intersect(rect) {
                Some(clipped) => clipped,
                None => continue,
            },
            None => quad,
        };
        let Some(trimmed) = trim_outside(&disk.geometry, quad)? else {
            continue;
        };
        let mut bands = Vec::new();
        if equator > trimmed.min_y() && equator < trimmed.max_y() {
            let upper =
                PixelRect::from_edges(trimmed.min_x(), trimmed.min_y(), trimmed.max_x(), equator)?;
            let lower =
                PixelRect::from_edges(trimmed.min_x(), equator, trimmed.max_x(), trimmed.max_y())?;
            if let Some(upper) = trim_outside(&disk.geometry, upper)? {
                subdivide_monotonic_band(&disk.geometry, upper, min_saved_quads, &mut bands)?;
            }
            if let Some(lower) = trim_outside(&disk.geometry, lower)? {
                subdivide_monotonic_band(&disk.geometry, lower, min_saved_quads, &mut bands)?;
            }
        } else {
            subdivide_monotonic_band(&disk.geometry, trimmed, min_saved_quads, &mut bands)?;
        }
        covered.extend(bands);
    }
    Ok(covered)
}
