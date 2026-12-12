// SPDX-License-Identifier: GPL-3.0-only
mod trim;

use super::{AxisRrectGeometry, Containment};
use crate::packing::geometry::INSET_OF_THE_ARC_MIDPOINT_PER_RADIUS;
use lavashell_draw::{DrawError, PixelRect};
use std::f64::consts::SQRT_2;
pub(super) use trim::{is_outside_both, is_strictly_outside, trim_outside};

const FRAGMENT_QUAD_SIDE: f64 = 2.0;

pub(super) struct SplitAxisQuads {
    pub(super) interior: Vec<PixelRect>,
    pub(super) rim: Vec<PixelRect>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum QuadClass {
    Inside,
    Outside,
    Rim,
}

#[derive(Clone, Copy)]
enum FlapOrientation {
    Horizontal,
    Vertical,
}

#[derive(Clone, Copy)]
enum CapSide {
    Low,
    High,
}

struct SideFlapSpec {
    orientation: FlapOrientation,
    cap_side: CapSide,
    tangent: [f64; 2],
    flap_tangent: [f64; 2],
    strip_normal: [f64; 2],
    flap_split: f64,
}

struct Splitter<'shape> {
    geometry: &'shape AxisRrectGeometry,
    narrowed: &'shape AxisRrectGeometry,
    out: SplitAxisQuads,
}

struct RimSplit {
    inside: Option<PixelRect>,
    rim: [Option<PixelRect>; 2],
    cost: f64,
}

fn flap_insets() -> (f64, f64) {
    let cos = (1.0 + 17.0_f64.sqrt()) / (4.0 * SQRT_2);
    let sin = (1.0 - cos * cos).sqrt();
    (1.0 - cos, 1.0 - sin)
}

fn non_empty_rect(
    min_x: f64,
    min_y: f64,
    max_x: f64,
    max_y: f64,
) -> Result<Option<PixelRect>, DrawError> {
    (min_x < max_x && min_y < max_y)
        .then(|| PixelRect::from_edges(min_x, min_y, max_x, max_y))
        .transpose()
}

pub(super) fn fragment_quad_count(rect: PixelRect) -> f64 {
    let cols =
        (rect.max_x() / FRAGMENT_QUAD_SIDE).ceil() - (rect.min_x() / FRAGMENT_QUAD_SIDE).floor();
    let rows =
        (rect.max_y() / FRAGMENT_QUAD_SIDE).ceil() - (rect.min_y() / FRAGMENT_QUAD_SIDE).floor();
    cols * rows
}

const fn oriented_edges(
    orientation: FlapOrientation,
    tangent: [f64; 2],
    normal: [f64; 2],
) -> [f64; 4] {
    match orientation {
        FlapOrientation::Horizontal => [tangent[0], normal[0], tangent[1], normal[1]],
        FlapOrientation::Vertical => [normal[0], tangent[0], normal[1], tangent[1]],
    }
}

fn oriented_axes(orientation: FlapOrientation, rect: PixelRect) -> ([f64; 2], [f64; 2]) {
    match orientation {
        FlapOrientation::Horizontal => ([rect.min_x(), rect.max_x()], [rect.min_y(), rect.max_y()]),
        FlapOrientation::Vertical => ([rect.min_y(), rect.max_y()], [rect.min_x(), rect.max_x()]),
    }
}

impl Splitter<'_> {
    fn classify(&self, rect: PixelRect) -> Result<QuadClass, DrawError> {
        if is_strictly_outside(self.narrowed, rect) {
            Ok(QuadClass::Outside)
        } else if self.geometry.contains_rect(rect)? == Containment::Enclosed {
            Ok(QuadClass::Inside)
        } else {
            Ok(QuadClass::Rim)
        }
    }

    fn trim_edges(&self, edges: [f64; 4]) -> Result<Option<PixelRect>, DrawError> {
        let Some(rect) = non_empty_rect(edges[0], edges[1], edges[2], edges[3])? else {
            return Ok(None);
        };
        trim_outside(self.narrowed, rect)
    }

    fn best_rim_split(&self, rect: PixelRect) -> Result<Option<RimSplit>, DrawError> {
        let (x0, y0, x1, y1) = (rect.min_x(), rect.min_y(), rect.max_x(), rect.max_y());
        let mid_x = f64::midpoint(x0, x1).floor();
        let mid_y = f64::midpoint(y0, y1).floor();
        if mid_x - x0 < FRAGMENT_QUAD_SIDE
            || x1 - mid_x < FRAGMENT_QUAD_SIDE
            || mid_y - y0 < FRAGMENT_QUAD_SIDE
            || y1 - mid_y < FRAGMENT_QUAD_SIDE
        {
            return Ok(None);
        }
        let quadrants = [
            (
                PixelRect::from_edges(x0, y0, mid_x, mid_y)?,
                [
                    ([mid_x, y0, x1, mid_y], [x0, mid_y, x1, y1]),
                    ([mid_x, y0, x1, y1], [x0, mid_y, mid_x, y1]),
                ],
            ),
            (
                PixelRect::from_edges(mid_x, y0, x1, mid_y)?,
                [
                    ([x0, y0, mid_x, mid_y], [x0, mid_y, x1, y1]),
                    ([x0, y0, mid_x, y1], [mid_x, mid_y, x1, y1]),
                ],
            ),
            (
                PixelRect::from_edges(x0, mid_y, mid_x, y1)?,
                [
                    ([x0, y0, x1, mid_y], [mid_x, mid_y, x1, y1]),
                    ([x0, y0, mid_x, mid_y], [mid_x, y0, x1, y1]),
                ],
            ),
            (
                PixelRect::from_edges(mid_x, mid_y, x1, y1)?,
                [
                    ([x0, y0, x1, mid_y], [x0, mid_y, mid_x, y1]),
                    ([x0, y0, mid_x, y1], [mid_x, y0, x1, mid_y]),
                ],
            ),
        ];
        let base_cost = fragment_quad_count(rect);
        let mut best: Option<RimSplit> = None;
        for (quadrant, complements) in quadrants {
            let (inside, inside_cost) = match self.classify(quadrant)? {
                QuadClass::Inside => (Some(quadrant), fragment_quad_count(quadrant)),
                QuadClass::Outside => (None, 0.0),
                QuadClass::Rim => continue,
            };
            for (first_edges, second_edges) in complements {
                let first = self.trim_edges(first_edges)?;
                let second = self.trim_edges(second_edges)?;
                let cost = inside_cost
                    + first.map_or(0.0, fragment_quad_count)
                    + second.map_or(0.0, fragment_quad_count);
                if cost < base_cost && best.as_ref().is_none_or(|current| cost < current.cost) {
                    best = Some(RimSplit {
                        inside,
                        rim: [first, second],
                        cost,
                    });
                }
            }
        }
        Ok(best)
    }

    fn push_classified(&mut self, rect: PixelRect, refine_rim: bool) -> Result<(), DrawError> {
        let Some(rect) = trim_outside(self.narrowed, rect)? else {
            return Ok(());
        };
        if self.geometry.contains_rect(rect)? == Containment::Enclosed {
            self.out.interior.push(rect);
            return Ok(());
        }
        if refine_rim && let Some(split) = self.best_rim_split(rect)? {
            if let Some(inside) = split.inside {
                self.out.interior.push(inside);
            }
            for piece in split.rim.into_iter().flatten() {
                self.push_classified(piece, false)?;
            }
            return Ok(());
        }
        self.out.rim.push(rect);
        Ok(())
    }

    fn push_edges(&mut self, edges: [f64; 4], refine_rim: bool) -> Result<(), DrawError> {
        if let Some(rect) = non_empty_rect(edges[0], edges[1], edges[2], edges[3])? {
            self.push_classified(rect, refine_rim)?;
        }
        Ok(())
    }

    fn split_horizontal_band(
        &mut self,
        quad: PixelRect,
        y_a: f64,
        y_b: f64,
    ) -> Result<(), DrawError> {
        let [bx0, by0, bx1, by1] = self.narrowed.bounds;
        let [tl, tr, br, bl] = self.narrowed.corners;
        let (qx0, qy0, qx1, qy1) = (quad.min_x(), quad.min_y(), quad.max_x(), quad.max_y());
        let left_edge = bx0.ceil().clamp(qx0, qx1);
        let right_edge = bx1.floor().clamp(left_edge, qx1);
        let top_edge = by0.ceil().clamp(qy0, y_a);
        let bottom_edge = by1.floor().clamp(y_b, qy1);

        self.push_edges([qx0, qy0, qx1, top_edge], false)?;
        if top_edge < y_a {
            let top_left_x = (bx0 + tl[0]).ceil().clamp(qx0, qx1);
            let top_right_x = (bx1 - tr[0]).floor().clamp(top_left_x, qx1);
            self.push_edges([qx0, top_edge, top_left_x, y_a], false)?;
            self.push_edges([top_left_x, top_edge, top_right_x, y_a], false)?;
            self.push_edges([top_right_x, top_edge, qx1, y_a], false)?;
        }
        if y_a < y_b {
            self.push_edges([qx0, y_a, left_edge, y_b], false)?;
            self.push_edges([left_edge, y_a, right_edge, y_b], false)?;
            self.push_edges([right_edge, y_a, qx1, y_b], false)?;
        }
        if y_b < bottom_edge {
            let bottom_left_x = (bx0 + bl[0]).ceil().clamp(qx0, qx1);
            let bottom_right_x = (bx1 - br[0]).floor().clamp(bottom_left_x, qx1);
            self.push_edges([qx0, y_b, bottom_left_x, bottom_edge], false)?;
            self.push_edges([bottom_left_x, y_b, bottom_right_x, bottom_edge], false)?;
            self.push_edges([bottom_right_x, y_b, qx1, bottom_edge], false)?;
        }
        self.push_edges([qx0, bottom_edge, qx1, qy1], false)
    }

    fn split_vertical_band(
        &mut self,
        quad: PixelRect,
        x_a: f64,
        x_b: f64,
    ) -> Result<(), DrawError> {
        let by0 = self.narrowed.bounds[1];
        let by1 = self.narrowed.bounds[3];
        let top_left_ry = self.narrowed.corners[0][1];
        let top_right_ry = self.narrowed.corners[1][1];
        let (qx0, qy0, qx1, qy1) = (quad.min_x(), quad.min_y(), quad.max_x(), quad.max_y());
        let top_edge = by0.ceil().clamp(qy0, qy1);
        let bottom_edge = by1.floor().clamp(top_edge, qy1);

        if qx0 < x_a {
            let left_mid = (by0 + top_left_ry).round().clamp(qy0, qy1);
            self.push_edges([qx0, qy0, x_a, left_mid], false)?;
            self.push_edges([qx0, left_mid, x_a, qy1], false)?;
        }
        if x_a < x_b {
            self.push_edges([x_a, qy0, x_b, top_edge], false)?;
            self.push_edges([x_a, top_edge, x_b, bottom_edge], false)?;
            self.push_edges([x_a, bottom_edge, x_b, qy1], false)?;
        }
        if x_b < qx1 {
            let right_mid = (by0 + top_right_ry).round().clamp(qy0, qy1);
            self.push_edges([x_b, qy0, qx1, right_mid], false)?;
            self.push_edges([x_b, right_mid, qx1, qy1], false)?;
        }
        Ok(())
    }

    fn split_side_flap(&mut self, spec: &SideFlapSpec) -> Result<(), DrawError> {
        let strip_edges = oriented_edges(spec.orientation, spec.tangent, spec.strip_normal);
        let Some(strip) = self.trim_edges(strip_edges)? else {
            return Ok(());
        };
        let (tangent, normal) = oriented_axes(spec.orientation, strip);
        let flap_t0 = spec.flap_tangent[0].clamp(tangent[0], tangent[1]);
        let flap_t1 = spec.flap_tangent[1].clamp(flap_t0, tangent[1]);
        let split_n = spec.flap_split.clamp(normal[0], normal[1]);
        let (cap_normal, flap_normal) = match spec.cap_side {
            CapSide::Low => ([normal[0], split_n], [split_n, normal[1]]),
            CapSide::High => ([split_n, normal[1]], [normal[0], split_n]),
        };
        let flap_edges = oriented_edges(spec.orientation, [flap_t0, flap_t1], flap_normal);
        if let Some(flap) =
            non_empty_rect(flap_edges[0], flap_edges[1], flap_edges[2], flap_edges[3])?
            && flap.width() >= FRAGMENT_QUAD_SIDE
            && flap.height() >= FRAGMENT_QUAD_SIDE
            && self.geometry.contains_rect(flap)? == Containment::Enclosed
        {
            let cap = self.trim_edges(oriented_edges(
                spec.orientation,
                [flap_t0, flap_t1],
                cap_normal,
            ))?;
            let lo_shoulder = self.trim_edges(oriented_edges(
                spec.orientation,
                [tangent[0], flap_t0],
                normal,
            ))?;
            let hi_shoulder = self.trim_edges(oriented_edges(
                spec.orientation,
                [flap_t1, tangent[1]],
                normal,
            ))?;
            let split_cost = fragment_quad_count(flap)
                + cap.map_or(0.0, fragment_quad_count)
                + lo_shoulder.map_or(0.0, fragment_quad_count)
                + hi_shoulder.map_or(0.0, fragment_quad_count);
            if split_cost < fragment_quad_count(strip) {
                self.out.interior.push(flap);
                if let Some(cap) = cap {
                    self.push_classified(cap, false)?;
                }
                if let Some(lo_shoulder) = lo_shoulder {
                    self.push_classified(lo_shoulder, true)?;
                }
                if let Some(hi_shoulder) = hi_shoulder {
                    self.push_classified(hi_shoulder, true)?;
                }
                return Ok(());
            }
        }
        self.push_classified(strip, false)
    }

    fn split_ellipse(&mut self, quad: PixelRect) -> Result<(), DrawError> {
        let [bx0, by0, bx1, by1] = self.narrowed.bounds;
        let [tl, tr, br, bl] = self.narrowed.corners;
        let (qx0, qy0, qx1, qy1) = (quad.min_x(), quad.min_y(), quad.max_x(), quad.max_y());

        let cx0 = (bx0 + tl[0].max(bl[0]) * INSET_OF_THE_ARC_MIDPOINT_PER_RADIUS)
            .ceil()
            .clamp(qx0, qx1);
        let cx1 = (bx1 - tr[0].max(br[0]) * INSET_OF_THE_ARC_MIDPOINT_PER_RADIUS)
            .floor()
            .clamp(cx0, qx1);
        let cy0 = (by0 + tl[1].max(tr[1]) * INSET_OF_THE_ARC_MIDPOINT_PER_RADIUS)
            .ceil()
            .clamp(qy0, qy1);
        let cy1 = (by1 - bl[1].max(br[1]) * INSET_OF_THE_ARC_MIDPOINT_PER_RADIUS)
            .floor()
            .clamp(cy0, qy1);

        let Some(center) = non_empty_rect(cx0, cy0, cx1, cy1)? else {
            return self.push_classified(quad, true);
        };
        if self.geometry.contains_rect(center)? != Containment::Enclosed {
            return self.push_classified(quad, true);
        }
        self.out.interior.push(center);

        let (flap_normal, flap_tangent) = flap_insets();
        let top_y = (by0 + tl[1].max(tr[1]) * flap_normal)
            .ceil()
            .clamp(qy0, cy0);
        let bottom_y = (by1 - bl[1].max(br[1]) * flap_normal)
            .floor()
            .clamp(cy1, qy1);
        let left_x = (bx0 + tl[0].max(bl[0]) * flap_normal)
            .ceil()
            .clamp(qx0, cx0);
        let right_x = (bx1 - tr[0].max(br[0]) * flap_normal)
            .floor()
            .clamp(cx1, qx1);
        let top_t0 = (bx0 + tl[0] * flap_tangent).ceil().clamp(cx0, cx1);
        let bottom_t0 = (bx0 + bl[0] * flap_tangent).ceil().clamp(cx0, cx1);
        let left_t0 = (by0 + tl[1] * flap_tangent).ceil().clamp(cy0, cy1);
        let right_t0 = (by0 + tr[1] * flap_tangent).ceil().clamp(cy0, cy1);
        let sides = [
            SideFlapSpec {
                orientation: FlapOrientation::Horizontal,
                cap_side: CapSide::Low,
                tangent: [qx0, qx1],
                flap_tangent: [
                    top_t0,
                    (bx1 - tr[0] * flap_tangent).floor().clamp(top_t0, cx1),
                ],
                strip_normal: [qy0, cy0],
                flap_split: top_y,
            },
            SideFlapSpec {
                orientation: FlapOrientation::Horizontal,
                cap_side: CapSide::High,
                tangent: [qx0, qx1],
                flap_tangent: [
                    bottom_t0,
                    (bx1 - br[0] * flap_tangent).floor().clamp(bottom_t0, cx1),
                ],
                strip_normal: [cy1, qy1],
                flap_split: bottom_y,
            },
            SideFlapSpec {
                orientation: FlapOrientation::Vertical,
                cap_side: CapSide::Low,
                tangent: [cy0, cy1],
                flap_tangent: [
                    left_t0,
                    (by1 - bl[1] * flap_tangent).floor().clamp(left_t0, cy1),
                ],
                strip_normal: [qx0, cx0],
                flap_split: left_x,
            },
            SideFlapSpec {
                orientation: FlapOrientation::Vertical,
                cap_side: CapSide::High,
                tangent: [cy0, cy1],
                flap_tangent: [
                    right_t0,
                    (by1 - br[1] * flap_tangent).floor().clamp(right_t0, cy1),
                ],
                strip_normal: [cx1, qx1],
                flap_split: right_x,
            },
        ];
        for side in &sides {
            self.split_side_flap(side)?;
        }
        Ok(())
    }
}

pub(super) fn split_axis_quads(
    geometry: &AxisRrectGeometry,
    narrowed: &AxisRrectGeometry,
    quads: &[PixelRect],
) -> Result<SplitAxisQuads, DrawError> {
    let [bx0, by0, bx1, by1] = narrowed.bounds;
    let [tl, tr, br, bl] = narrowed.corners;
    let h_y0 = (by0 + tl[1].max(tr[1])).ceil();
    let h_y1 = (by1 - bl[1].max(br[1])).floor();
    let v_x0 = (bx0 + tl[0].max(bl[0])).ceil();
    let v_x1 = (bx1 - tr[0].max(br[0])).floor();
    let has_horizontal_band = h_y0 < h_y1 && bx0.ceil() < bx1.floor();
    let has_vertical_band = v_x0 < v_x1 && by0.ceil() < by1.floor();

    let mut splitter = Splitter {
        geometry,
        narrowed,
        out: SplitAxisQuads {
            interior: Vec::new(),
            rim: Vec::new(),
        },
    };
    for &quad in quads {
        if is_strictly_outside(narrowed, quad) {
            continue;
        }
        if geometry.contains_rect(quad)? == Containment::Enclosed {
            splitter.out.interior.push(quad);
            continue;
        }
        if has_horizontal_band {
            let y_a = h_y0.clamp(quad.min_y(), quad.max_y());
            let y_b = h_y1.clamp(y_a, quad.max_y());
            splitter.split_horizontal_band(quad, y_a, y_b)?;
        } else if has_vertical_band {
            let x_a = v_x0.clamp(quad.min_x(), quad.max_x());
            let x_b = v_x1.clamp(x_a, quad.max_x());
            splitter.split_vertical_band(quad, x_a, x_b)?;
        } else {
            splitter.split_ellipse(quad)?;
        }
    }
    Ok(splitter.out)
}
