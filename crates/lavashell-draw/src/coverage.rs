// SPDX-License-Identifier: GPL-3.0-only
use crate::clip::ClipSide;
use crate::geometry::PixelRect;
use crate::path::{FillRule, FlatSegment};
use crate::placement::Placement;
use crate::primitive::{PrimitiveOp, PrimitiveShape};
use crate::shadow::{DeviceRowDensity, ShadowInterior, ShadowParameters};
use crate::shape::{ClipOutline, ClipStack, PathShape, RoundedRectShape, ShapeArena};
use std::iter;
use std::ops::Range;

mod edge;
mod outline;
mod polynomial;

pub use edge::{BranchSide, EdgeLine, EllipseBranch, OutlineEdge};
pub use outline::{ConvexOutline, OutlinePiece};

#[derive(Clone, Debug)]
enum RegionOutline {
    Convex(ConvexOutline),
    Path(PathShape),
}

#[derive(Clone, Debug)]
struct Region {
    outline: RegionOutline,
    side: ClipSide,
    to_local: [f64; 2],
}

impl Region {
    fn inside(outline: RegionOutline) -> Self {
        Self {
            outline,
            side: ClipSide::Inside,
            to_local: [0.0, 0.0],
        }
    }

    fn outside(outline: RegionOutline) -> Self {
        Self {
            side: ClipSide::Outside,
            ..Self::inside(outline)
        }
    }

    fn bounds(&self) -> PixelRect {
        let bounds = match &self.outline {
            RegionOutline::Convex(outline) => outline.bounds(),
            RegionOutline::Path(path) => path.bounds(),
        };
        bounds.translated(self.to_local)
    }

    const fn is_convex(&self) -> bool {
        matches!(self.outline, RegionOutline::Convex(_))
    }

    fn holds_at(&self, winding: i32) -> bool {
        let rule = match &self.outline {
            RegionOutline::Convex(_) => FillRule::EvenOdd,
            RegionOutline::Path(path) => path.rule(),
        };
        rule.is_inside(winding) == (self.side == ClipSide::Inside)
    }

    fn push_edges(&self, region: usize, (top, bottom): (f64, f64), edges: &mut Vec<RowEdge>) {
        let [x, y] = self.to_local;
        let mut push = |low: f64, high: f64, edge: OutlineEdge, winding: i32| {
            let (low, high) = (low + y, high + y);
            if low < bottom && high > top {
                edges.push(RowEdge {
                    edge: edge.translated([x, y]),
                    low,
                    high,
                    region,
                    winding,
                });
            }
        };
        match &self.outline {
            RegionOutline::Convex(outline) => {
                for piece in outline.pieces() {
                    let (low, high) = piece.rows();
                    push(low, high, piece.edge(), 1);
                }
            }
            RegionOutline::Path(path) => {
                for &segment in path.segments() {
                    let (low, high) = segment.y_range();
                    if low < high {
                        push(
                            low,
                            high,
                            OutlineEdge::of_segment(segment),
                            segment.winding(),
                        );
                    }
                }
            }
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct RowEdge {
    edge: OutlineEdge,
    low: f64,
    high: f64,
    region: usize,
    winding: i32,
}

#[derive(Clone, Debug)]
pub struct PixelCoverage {
    local_from_device: [f64; 2],
    bounds: Vec<PixelRect>,
    regions: Vec<Region>,
    density: Option<ShadowParameters>,
}

impl PixelCoverage {
    #[must_use]
    pub fn of_primitive(op: &PrimitiveOp, shapes: &ShapeArena) -> Self {
        let convex = |id| RegionOutline::Convex(ConvexOutline::of(shapes.shape(id)));
        let (regions, density) = match op.shape() {
            PrimitiveShape::RoundedRect(shape) => (vec![Region::inside(convex(*shape))], None),
            PrimitiveShape::Band { outer, inner } => (
                vec![
                    Region::inside(convex(*outer)),
                    Region::outside(convex(*inner)),
                ],
                None,
            ),
            PrimitiveShape::Path(path) => (
                vec![Region::inside(RegionOutline::Path(path.clone()))],
                None,
            ),
            PrimitiveShape::Shadow { caster, params } => {
                let cut = match params.interior() {
                    ShadowInterior::Drawn => None,
                    ShadowInterior::Cut => Some(Region::outside(convex(*caster))),
                };
                (cut.into_iter().collect(), Some(*params))
            }
            PrimitiveShape::Glyphs(_) => (Vec::new(), None),
        };
        Self::new(regions, density, op.clip(), op.placement(), shapes)
    }

    #[must_use]
    pub fn of_region(
        shape: &RoundedRectShape,
        clip: Option<ClipStack>,
        placement: Placement,
        shapes: &ShapeArena,
    ) -> Self {
        let region = Region::inside(RegionOutline::Convex(ConvexOutline::of(shape)));
        Self::new(vec![region], None, clip, placement, shapes)
    }

    pub(crate) fn of_path(path: &PathShape) -> Self {
        Self::of_path_under(path, None, Placement::ROOT, &ShapeArena::default())
    }

    pub(crate) fn of_path_under(
        path: &PathShape,
        clip: Option<ClipStack>,
        placement: Placement,
        shapes: &ShapeArena,
    ) -> Self {
        let region = Region::inside(RegionOutline::Path(path.clone()));
        Self::new(vec![region], None, clip, placement, shapes)
    }

    #[must_use]
    pub fn of_clip(clip: Option<ClipStack>, placement: Placement, shapes: &ShapeArena) -> Self {
        Self::new(Vec::new(), None, clip, placement, shapes)
    }

    fn new(
        mut regions: Vec<Region>,
        density: Option<ShadowParameters>,
        clip: Option<ClipStack>,
        placement: Placement,
        shapes: &ShapeArena,
    ) -> Self {
        let local_from_device = placement.offset().map(|offset| -f64::from(offset));
        let stacks = [(clip, [0.0, 0.0]), (placement.clip(), local_from_device)]
            .into_iter()
            .filter_map(|(stack, local_from_stack)| Some((stack?, local_from_stack)));
        let mut bounds = Vec::new();
        for (stack, to_local) in stacks {
            bounds.extend(
                stack
                    .bounds()
                    .map(|stack_bounds| stack_bounds.translated(to_local)),
            );
            let convex = (shapes.clip_shapes(stack).iter()).map(|shape| Region {
                to_local,
                ..Region::inside(RegionOutline::Convex(ConvexOutline::of(shape)))
            });
            let outlines = (shapes.outline_clips(stack).iter()).map(|clip| Region {
                outline: match clip.outline() {
                    ClipOutline::RoundedRect(shape) => {
                        RegionOutline::Convex(ConvexOutline::of(shapes.shape(*shape)))
                    }
                    ClipOutline::Path(path) => RegionOutline::Path(path.clone()),
                },
                side: clip.side(),
                to_local,
            });
            regions.extend(convex.chain(outlines));
        }
        bounds.extend(
            (regions.iter())
                .filter(|region| region.side == ClipSide::Inside)
                .map(Region::bounds),
        );
        Self {
            local_from_device,
            bounds,
            regions,
            density,
        }
    }

    #[must_use]
    pub fn row(&self, y: u32) -> CoverageRow<'_> {
        let pixel_row = PixelRect::pixel(0, y).translated(self.local_from_device);
        let (top, bottom) = (self.bounds.iter()).fold(
            (pixel_row.min_y(), pixel_row.max_y()),
            |(top, bottom), bounds| (top.max(bounds.min_y()), bottom.min(bounds.max_y())),
        );
        let mut row = CoverageRow {
            coverage: self,
            y,
            density: (self.density.as_ref()).map(|density| density.device_row(pixel_row)),
            strips: Vec::new(),
            edges: Vec::new(),
            edge_free: Vec::new(),
        };
        if bottom > top {
            row.divide_into_strips((top, bottom));
        }
        row
    }
}

#[derive(Clone, Copy, Debug)]
struct StripEdge {
    edge: OutlineEdge,
    leftmost_after: f64,
    rightmost_before: f64,
    holds_after: bool,
}

#[derive(Clone, Debug)]
struct Strip {
    top: f64,
    bottom: f64,
    edges: Range<usize>,
    holds_at_start: bool,
}

#[derive(Clone, Copy, Debug)]
struct EdgeFreeSpan {
    left: f64,
    right: f64,
    height_inside: f64,
}

pub struct CoverageRow<'coverage> {
    coverage: &'coverage PixelCoverage,
    y: u32,
    density: Option<DeviceRowDensity<'coverage>>,
    strips: Vec<Strip>,
    edges: Vec<StripEdge>,
    edge_free: Vec<EdgeFreeSpan>,
}

impl CoverageRow<'_> {
    fn divide_into_strips(&mut self, band: (f64, f64)) {
        let regions = &self.coverage.regions;
        let mut edges = Vec::new();
        for (index, region) in regions.iter().enumerate() {
            region.push_edges(index, band, &mut edges);
        }
        let (top, bottom) = band;
        let mut events: Vec<f64> = [top, bottom]
            .into_iter()
            .chain(edges.iter().flat_map(|edge| [edge.low, edge.high]))
            .collect();
        for (index, first) in edges.iter().enumerate() {
            for second in &edges[index + 1..] {
                if first.region == second.region && regions[first.region].is_convex() {
                    continue;
                }
                let (from, to) = (first.low.max(second.low), first.high.min(second.high));
                if from < to {
                    events.extend(first.edge.crossings(second.edge, from, to));
                }
            }
        }
        events.retain(|event| (top..=bottom).contains(event));
        events.sort_by(f64::total_cmp);
        events.dedup();
        let holds_at_start = regions.iter().all(|region| region.holds_at(0));
        let mut windings = vec![0; regions.len()];
        let mut crossed: Vec<(f64, RowEdge)> = Vec::new();
        let mut reaches = Vec::new();
        for window in events.windows(2) {
            let (top, bottom) = (window[0], window[1]);
            let middle = f64::midpoint(top, bottom);
            crossed.clear();
            crossed.extend(
                (edges.iter())
                    .filter(|edge| edge.low <= top && bottom <= edge.high)
                    .map(|edge| (edge.edge.x_at(middle), *edge)),
            );
            crossed.sort_by(|a, b| a.0.total_cmp(&b.0));
            windings.fill(0);
            let first = self.edges.len();
            let mut rightmost = f64::NEG_INFINITY;
            for &(_, crossing) in &crossed {
                windings[crossing.region] += crossing.winding;
                let (low, high) = crossing.edge.x_range(top, bottom);
                reaches.push((low, high));
                rightmost = rightmost.max(high);
                self.edges.push(StripEdge {
                    edge: crossing.edge,
                    leftmost_after: low,
                    rightmost_before: rightmost,
                    holds_after: (regions.iter().zip(&windings))
                        .all(|(region, &winding)| region.holds_at(winding)),
                });
            }
            let mut leftmost = f64::INFINITY;
            for edge in self.edges[first..].iter_mut().rev() {
                leftmost = leftmost.min(edge.leftmost_after);
                edge.leftmost_after = leftmost;
            }
            self.strips.push(Strip {
                top,
                bottom,
                edges: first..self.edges.len(),
                holds_at_start,
            });
        }
        self.find_edge_free_spans(reaches);
    }

    fn find_edge_free_spans(&mut self, mut reaches: Vec<(f64, f64)>) {
        reaches.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut busy: Vec<(f64, f64)> = Vec::with_capacity(reaches.len());
        for (low, high) in reaches {
            match busy.last_mut() {
                Some(last) if low <= last.1 => last.1 = last.1.max(high),
                _ => busy.push((low, high)),
            }
        }
        let lefts = iter::once(f64::NEG_INFINITY).chain(busy.iter().map(|span| span.1));
        let rights = (busy.iter().map(|span| span.0)).chain(iter::once(f64::INFINITY));
        for (left, right) in lefts.zip(rights) {
            let height_inside = (self.strips.iter())
                .filter(|strip| strip.holds_beyond(&self.edges[strip.edges.clone()], left))
                .map(|strip| strip.bottom - strip.top)
                .sum();
            self.edge_free.push(EdgeFreeSpan {
                left,
                right,
                height_inside,
            });
        }
    }

    #[must_use]
    pub fn at(&self, x: u32) -> f64 {
        let pixel = PixelRect::pixel(x, self.y).translated(self.coverage.local_from_device);
        let (left, right) = (self.coverage.bounds.iter())
            .fold((pixel.min_x(), pixel.max_x()), |(left, right), bounds| {
                (left.max(bounds.min_x()), right.min(bounds.max_x()))
            });
        if right <= left {
            return 0.0;
        }
        let edge_free = (self.edge_free)
            .partition_point(|span| span.left <= left)
            .checked_sub(1)
            .map(|span| self.edge_free[span])
            .filter(|span| right <= span.right);
        let area = match edge_free {
            Some(span) => (right - left) * span.height_inside,
            None => (self.strips.iter())
                .map(|strip| strip.area_within(&self.edges[strip.edges.clone()], (left, right)))
                .sum(),
        };
        (self.density.as_ref())
            .filter(|_| area != 0.0)
            .map_or(area, |density| density.over_pixel(pixel) * area)
    }
}

impl Strip {
    fn holds_beyond(&self, edges: &[StripEdge], left: f64) -> bool {
        edges
            .partition_point(|edge| edge.rightmost_before <= left)
            .checked_sub(1)
            .map_or(self.holds_at_start, |before| edges[before].holds_after)
    }

    fn area_within(&self, edges: &[StripEdge], (left, right): (f64, f64)) -> f64 {
        let first = edges.partition_point(|edge| edge.rightmost_before <= left);
        let end = first + edges[first..].partition_point(|edge| edge.leftmost_after < right);
        let mut holds = self.holds_beyond(edges, left);
        let mut area = 0.0;
        for edge in &edges[first..end] {
            if edge.holds_after != holds {
                let left_of_edge =
                    (edge.edge).area_left_of_within(self.top, self.bottom, (left, right));
                area += if holds { left_of_edge } else { -left_of_edge };
                holds = edge.holds_after;
            }
        }
        if holds {
            area += (right - left) * (self.bottom - self.top);
        }
        area
    }
}

pub(crate) fn inside_spans(segments: &[FlatSegment], rule: FillRule, y: f64) -> Vec<(f64, f64)> {
    let mut crossings: Vec<(f64, i32)> = (segments.iter())
        .filter_map(|segment| {
            let (low, high) = segment.y_range();
            (low <= y && y < high)
                .then(|| (OutlineEdge::of_segment(*segment).x_at(y), segment.winding()))
        })
        .collect();
    crossings.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut winding = 0;
    crossings
        .windows(2)
        .filter_map(|pair| {
            winding += pair[0].1;
            rule.is_inside(winding).then_some((pair[0].0, pair[1].0))
        })
        .collect()
}

#[cfg(test)]
mod tests;
