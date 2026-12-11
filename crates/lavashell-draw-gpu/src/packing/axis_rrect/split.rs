// SPDX-License-Identifier: GPL-3.0-only
use super::{AxisRrectGeometry, Containment};
use crate::packing::geometry::INSET_OF_THE_ARC_MIDPOINT_PER_RADIUS;
use lavashell_draw::{DrawError, PixelRect};
use std::f64::consts::SQRT_2;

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
enum CornerQuadrant {
    TopLeft,
    TopRight,
    BottomRight,
    BottomLeft,
}

#[derive(Clone, Copy)]
enum FlapOrientation {
    Horizontal,
    Vertical,
}

struct SideFlapSpec {
    orientation: FlapOrientation,
    tangent_lo: f64,
    tangent_hi: f64,
    flap_tangent_lo: f64,
    flap_tangent_hi: f64,
    cap_normal: [f64; 2],
    flap_normal: [f64; 2],
    strip_normal: [f64; 2],
    lo_corner: CornerQuadrant,
    hi_corner: CornerQuadrant,
}

struct Splitter<'shape> {
    geometry: &'shape AxisRrectGeometry,
    narrowed: &'shape AxisRrectGeometry,
    out: SplitAxisQuads,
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

pub(super) fn is_strictly_outside(narrowed: &AxisRrectGeometry, rect: PixelRect) -> bool {
    let [bx0, by0, bx1, by1] = narrowed.bounds;
    let cx0 = rect.min_x().max(bx0);
    let cy0 = rect.min_y().max(by0);
    let cx1 = rect.max_x().min(bx1);
    let cy1 = rect.max_y().min(by1);
    if cx0 >= cx1 || cy0 >= cy1 {
        return true;
    }
    let [tl, tr, br, bl] = narrowed.corners;
    let corners = [
        (
            tl,
            cx1 <= bx0 + tl[0] && cy1 <= by0 + tl[1],
            bx0 + tl[0] - cx1,
            by0 + tl[1] - cy1,
        ),
        (
            tr,
            cx0 >= bx1 - tr[0] && cy1 <= by0 + tr[1],
            cx0 - (bx1 - tr[0]),
            by0 + tr[1] - cy1,
        ),
        (
            br,
            cx0 >= bx1 - br[0] && cy0 >= by1 - br[1],
            cx0 - (bx1 - br[0]),
            cy0 - (by1 - br[1]),
        ),
        (
            bl,
            cx1 <= bx0 + bl[0] && cy0 >= by1 - bl[1],
            bx0 + bl[0] - cx1,
            cy0 - (by1 - bl[1]),
        ),
    ];
    corners.into_iter().any(|([rx, ry], in_box, dx, dy)| {
        rx > 0.0 && ry > 0.0 && in_box && (dx / rx).hypot(dy / ry) >= 1.0
    })
}

pub(super) fn is_outside_both(
    geometry: &AxisRrectGeometry,
    narrowed: &AxisRrectGeometry,
    rect: PixelRect,
) -> bool {
    is_strictly_outside(geometry, rect) && is_strictly_outside(narrowed, rect)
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

    fn push_classified(&mut self, rect: PixelRect, refine_rim: bool) -> Result<(), DrawError> {
        match self.classify(rect)? {
            QuadClass::Outside => return Ok(()),
            QuadClass::Inside => {
                self.out.interior.push(rect);
                return Ok(());
            }
            QuadClass::Rim => {}
        }
        if refine_rim {
            let mid_x = f64::midpoint(rect.min_x(), rect.max_x()).floor();
            let mid_y = f64::midpoint(rect.min_y(), rect.max_y()).floor();
            if rect.min_x() < mid_x
                && mid_x < rect.max_x()
                && rect.min_y() < mid_y
                && mid_y < rect.max_y()
            {
                let children = [
                    PixelRect::from_edges(rect.min_x(), rect.min_y(), mid_x, mid_y)?,
                    PixelRect::from_edges(mid_x, rect.min_y(), rect.max_x(), mid_y)?,
                    PixelRect::from_edges(rect.min_x(), mid_y, mid_x, rect.max_y())?,
                    PixelRect::from_edges(mid_x, mid_y, rect.max_x(), rect.max_y())?,
                ];
                let mut classes = [QuadClass::Rim; 4];
                let mut improved = false;
                for (slot, child) in classes.iter_mut().zip(children) {
                    let class = self.classify(child)?;
                    *slot = class;
                    improved |= class != QuadClass::Rim;
                }
                if improved {
                    for (child, class) in children.into_iter().zip(classes) {
                        match class {
                            QuadClass::Inside => self.out.interior.push(child),
                            QuadClass::Rim => self.out.rim.push(child),
                            QuadClass::Outside => {}
                        }
                    }
                    return Ok(());
                }
            }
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

    fn push_corner(&mut self, edges: [f64; 4], corner: CornerQuadrant) -> Result<(), DrawError> {
        let Some(quad) = non_empty_rect(edges[0], edges[1], edges[2], edges[3])? else {
            return Ok(());
        };
        if is_strictly_outside(self.narrowed, quad) {
            return Ok(());
        }
        let (x0, y0, x1, y1) = (quad.min_x(), quad.min_y(), quad.max_x(), quad.max_y());
        let (sx, sy) = match corner {
            CornerQuadrant::TopLeft => ((x1 - 1.0).max(x0), (y1 - 1.0).max(y0)),
            CornerQuadrant::TopRight => ((x0 + 1.0).min(x1), (y1 - 1.0).max(y0)),
            CornerQuadrant::BottomRight => ((x0 + 1.0).min(x1), (y0 + 1.0).min(y1)),
            CornerQuadrant::BottomLeft => ((x1 - 1.0).max(x0), (y0 + 1.0).min(y1)),
        };
        let splits_x = x0 < sx && sx < x1;
        let splits_y = y0 < sy && sy < y1;
        if !(splits_x || splits_y) {
            return self.push_classified(quad, false);
        }
        for (ay0, ay1) in [(y0, sy), (sy, y1)] {
            for (ax0, ax1) in [(x0, sx), (sx, x1)] {
                self.push_edges([ax0, ay0, ax1, ay1], false)?;
            }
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
        let strip_edges = oriented_edges(
            spec.orientation,
            [spec.tangent_lo, spec.tangent_hi],
            spec.strip_normal,
        );
        let Some(strip) = non_empty_rect(
            strip_edges[0],
            strip_edges[1],
            strip_edges[2],
            strip_edges[3],
        )?
        else {
            return Ok(());
        };
        let flap_edges = oriented_edges(
            spec.orientation,
            [spec.flap_tangent_lo, spec.flap_tangent_hi],
            spec.flap_normal,
        );
        if let Some(flap) =
            non_empty_rect(flap_edges[0], flap_edges[1], flap_edges[2], flap_edges[3])?
            && self.geometry.contains_rect(flap)? == Containment::Enclosed
        {
            self.out.interior.push(flap);
            let lo_tangent = [spec.tangent_lo, spec.flap_tangent_lo];
            let mid_tangent = [spec.flap_tangent_lo, spec.flap_tangent_hi];
            let hi_tangent = [spec.flap_tangent_hi, spec.tangent_hi];
            self.push_corner(
                oriented_edges(spec.orientation, lo_tangent, spec.cap_normal),
                spec.lo_corner,
            )?;
            self.push_edges(
                oriented_edges(spec.orientation, mid_tangent, spec.cap_normal),
                false,
            )?;
            self.push_corner(
                oriented_edges(spec.orientation, hi_tangent, spec.cap_normal),
                spec.hi_corner,
            )?;
            self.push_edges(
                oriented_edges(spec.orientation, lo_tangent, spec.flap_normal),
                true,
            )?;
            self.push_edges(
                oriented_edges(spec.orientation, hi_tangent, spec.flap_normal),
                true,
            )?;
        } else {
            self.push_classified(strip, true)?;
        }
        Ok(())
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

        self.push_corner([qx0, qy0, cx0, cy0], CornerQuadrant::TopLeft)?;
        self.push_corner([cx1, qy0, qx1, cy0], CornerQuadrant::TopRight)?;
        self.push_corner([qx0, cy1, cx0, qy1], CornerQuadrant::BottomLeft)?;
        self.push_corner([cx1, cy1, qx1, qy1], CornerQuadrant::BottomRight)?;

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
                tangent_lo: cx0,
                tangent_hi: cx1,
                flap_tangent_lo: top_t0,
                flap_tangent_hi: (bx1 - tr[0] * flap_tangent).floor().clamp(top_t0, cx1),
                cap_normal: [qy0, top_y],
                flap_normal: [top_y, cy0],
                strip_normal: [qy0, cy0],
                lo_corner: CornerQuadrant::TopLeft,
                hi_corner: CornerQuadrant::TopRight,
            },
            SideFlapSpec {
                orientation: FlapOrientation::Horizontal,
                tangent_lo: cx0,
                tangent_hi: cx1,
                flap_tangent_lo: bottom_t0,
                flap_tangent_hi: (bx1 - br[0] * flap_tangent).floor().clamp(bottom_t0, cx1),
                cap_normal: [bottom_y, qy1],
                flap_normal: [cy1, bottom_y],
                strip_normal: [cy1, qy1],
                lo_corner: CornerQuadrant::BottomLeft,
                hi_corner: CornerQuadrant::BottomRight,
            },
            SideFlapSpec {
                orientation: FlapOrientation::Vertical,
                tangent_lo: cy0,
                tangent_hi: cy1,
                flap_tangent_lo: left_t0,
                flap_tangent_hi: (by1 - bl[1] * flap_tangent).floor().clamp(left_t0, cy1),
                cap_normal: [qx0, left_x],
                flap_normal: [left_x, cx0],
                strip_normal: [qx0, cx0],
                lo_corner: CornerQuadrant::TopLeft,
                hi_corner: CornerQuadrant::BottomLeft,
            },
            SideFlapSpec {
                orientation: FlapOrientation::Vertical,
                tangent_lo: cy0,
                tangent_hi: cy1,
                flap_tangent_lo: right_t0,
                flap_tangent_hi: (by1 - br[1] * flap_tangent).floor().clamp(right_t0, cy1),
                cap_normal: [right_x, qx1],
                flap_normal: [cx1, right_x],
                strip_normal: [cx1, qx1],
                lo_corner: CornerQuadrant::TopRight,
                hi_corner: CornerQuadrant::BottomRight,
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
