// SPDX-License-Identifier: GPL-3.0-only
use super::edge::{BranchSide, EllipseBranch, OutlineEdge};
use crate::geometry::PixelRect;
use crate::shape::{DeviceCorner, RoundedRectShape};
use std::f64::consts::{FRAC_PI_2, PI};

#[derive(Clone, Copy, Debug)]
pub struct OutlinePiece {
    low: f64,
    high: f64,
    edge: OutlineEdge,
}

impl OutlinePiece {
    #[must_use]
    pub const fn rows(self) -> (f64, f64) {
        (self.low, self.high)
    }

    #[must_use]
    pub const fn edge(self) -> OutlineEdge {
        self.edge
    }
}

#[derive(Clone, Debug)]
pub struct ConvexOutline {
    bounds: PixelRect,
    pieces: Vec<OutlinePiece>,
}

fn point_on_arc(corner: DeviceCorner, angle: f64) -> (f64, f64) {
    let (sin, cos) = (libm::sin(angle), libm::cos(angle));
    let ((center_x, center_y), start, end) =
        (corner.center(), corner.start_vector(), corner.end_vector());
    (
        center_x + start.0 * cos + end.0 * sin,
        center_y + start.1 * cos + end.1 * sin,
    )
}

fn branch_of(corner: DeviceCorner, side: BranchSide) -> OutlineEdge {
    let (center_x, center_y) = corner.center();
    OutlineEdge::Ellipse(EllipseBranch {
        center_x,
        center_y,
        slope: corner.slope(),
        width: corner.width(),
        reach: corner.reach(),
        side,
    })
}

fn push_arc_pieces(corner: DeviceCorner, pieces: &mut Vec<OutlinePiece>) {
    let (start, end) = (corner.start_vector(), corner.end_vector());
    let extreme = libm::atan2(end.1, start.1).rem_euclid(PI);
    let mut ends = vec![(0.0, corner.start_point())];
    if 0.0 < extreme && extreme < FRAC_PI_2 {
        ends.push((extreme, point_on_arc(corner, extreme)));
    }
    ends.push((FRAC_PI_2, corner.end_point()));
    let (center_x, center_y) = corner.center();
    for window in ends.windows(2) {
        let [(from, first), (to, last)] = [window[0], window[1]];
        let middle = point_on_arc(corner, f64::midpoint(from, to));
        let side = if middle.0 - center_x - corner.slope() * (middle.1 - center_y) > 0.0 {
            BranchSide::Right
        } else {
            BranchSide::Left
        };
        push_piece(pieces, first.1, last.1, branch_of(corner, side));
    }
}

impl ConvexOutline {
    #[must_use]
    pub fn of(shape: &RoundedRectShape) -> Self {
        let corners = shape.device_corners();
        let mut pieces = Vec::with_capacity(12);
        for (corner, &device) in corners.iter().enumerate() {
            if device.is_round() {
                push_arc_pieces(device, &mut pieces);
            }
            let (start, end) = (
                device.end_point(),
                corners[(corner + 1) % corners.len()].start_point(),
            );
            push_piece(
                &mut pieces,
                start.1,
                end.1,
                OutlineEdge::through(start, end),
            );
        }
        Self {
            bounds: shape.bounds(),
            pieces,
        }
    }

    #[must_use]
    pub const fn bounds(&self) -> PixelRect {
        self.bounds
    }

    #[must_use]
    pub fn pieces(&self) -> &[OutlinePiece] {
        &self.pieces
    }

    pub(crate) fn breaks(&self) -> impl Iterator<Item = f64> + '_ {
        self.pieces.iter().flat_map(|piece| [piece.low, piece.high])
    }

    pub(super) fn span_at(&self, y: f64) -> Option<(OutlineEdge, OutlineEdge)> {
        let mut crossing = (self.pieces.iter())
            .filter(|piece| piece.low < y && y < piece.high)
            .map(|piece| (piece.edge.x_at(y), piece.edge));
        let first = crossing.next()?;
        let second = crossing.next()?;
        Some(if first.0 <= second.0 {
            (first.1, second.1)
        } else {
            (second.1, first.1)
        })
    }
}

fn push_piece(pieces: &mut Vec<OutlinePiece>, first_y: f64, last_y: f64, edge: OutlineEdge) {
    let (low, high) = (first_y.min(last_y), first_y.max(last_y));
    if low < high {
        pieces.push(OutlinePiece { low, high, edge });
    }
}
