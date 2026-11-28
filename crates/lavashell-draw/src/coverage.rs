// SPDX-License-Identifier: GPL-3.0-only
use crate::geometry::PixelRect;
use crate::path::{FillRule, FlatSegment};
use crate::primitive::{PrimitiveOp, PrimitiveShape};
use crate::shadow::{ShadowInterior, ShadowParameters};
use crate::shape::{ClipStack, RoundedRectShape, ShapeArena};
use std::iter;
use std::sync::Arc;

mod edge;
mod outline;
mod polynomial;

pub use edge::{BranchSide, EdgeLine, EllipseBranch, OutlineEdge};
pub use outline::{ConvexOutline, OutlinePiece};

#[derive(Clone, Debug)]
enum CoverageRule {
    Inside(ConvexOutline),
    Band {
        outer: ConvexOutline,
        inner: ConvexOutline,
    },
    Path {
        segments: Arc<[FlatSegment]>,
        rule: FillRule,
    },
    Shadow {
        caster: ConvexOutline,
        params: ShadowParameters,
    },
    InsideClips,
}

#[derive(Clone, Debug)]
pub struct PixelCoverage {
    clip_bounds: Option<PixelRect>,
    clips: Vec<ConvexOutline>,
    rule: CoverageRule,
}

impl PixelCoverage {
    #[must_use]
    pub fn of_primitive(op: &PrimitiveOp, shapes: &ShapeArena) -> Self {
        let outline = |id| ConvexOutline::of(shapes.shape(id));
        let rule = match op.shape() {
            PrimitiveShape::RoundedRect(shape) => CoverageRule::Inside(outline(*shape)),
            PrimitiveShape::Band { outer, inner } => CoverageRule::Band {
                outer: outline(*outer),
                inner: outline(*inner),
            },
            PrimitiveShape::Path(path) => CoverageRule::Path {
                segments: path.shared_segments(),
                rule: path.rule(),
            },
            PrimitiveShape::Shadow { caster, params } => CoverageRule::Shadow {
                caster: outline(*caster),
                params: *params,
            },
        };
        Self::new(rule, op.clip(), shapes)
    }

    #[must_use]
    pub fn of_region(
        shape: &RoundedRectShape,
        clip: Option<ClipStack>,
        shapes: &ShapeArena,
    ) -> Self {
        Self::new(CoverageRule::Inside(ConvexOutline::of(shape)), clip, shapes)
    }

    #[must_use]
    pub fn of_clip(clip: ClipStack, shapes: &ShapeArena) -> Self {
        Self::new(CoverageRule::InsideClips, Some(clip), shapes)
    }

    fn new(rule: CoverageRule, clip: Option<ClipStack>, shapes: &ShapeArena) -> Self {
        Self {
            clip_bounds: clip.map(|clip| clip.bounds()),
            clips: (clip.map_or(&[][..], |clip| shapes.clip_shapes(clip)).iter())
                .map(ConvexOutline::of)
                .collect(),
            rule,
        }
    }

    #[must_use]
    pub fn row(&self, y: u32) -> CoverageRow<'_> {
        let pixel_row = PixelRect::pixel(0, y);
        let band =
            self.clip_bounds
                .map_or(Some((pixel_row.min_y(), pixel_row.max_y())), |bounds| {
                    let (top, bottom) = (
                        pixel_row.min_y().max(bounds.min_y()),
                        pixel_row.max_y().min(bounds.max_y()),
                    );
                    (bottom > top).then_some((top, bottom))
                });
        let path_strips = match (&self.rule, band) {
            (CoverageRule::Path { segments, rule }, Some(band)) => {
                path_strips(segments, *rule, band, &self.clips)
            }
            _ => Vec::new(),
        };
        CoverageRow {
            coverage: self,
            y,
            band,
            path_strips,
        }
    }
}

#[derive(Clone, Debug)]
struct PathStrip {
    top: f64,
    bottom: f64,
    inside: Vec<(OutlineEdge, OutlineEdge)>,
}

pub struct CoverageRow<'coverage> {
    coverage: &'coverage PixelCoverage,
    y: u32,
    band: Option<(f64, f64)>,
    path_strips: Vec<PathStrip>,
}

impl CoverageRow<'_> {
    #[must_use]
    pub fn at(&self, x: u32) -> f64 {
        let Some((top, bottom)) = self.band else {
            return 0.0;
        };
        let pixel = PixelRect::pixel(x, self.y);
        let (left, right) =
            self.coverage
                .clip_bounds
                .map_or((pixel.min_x(), pixel.max_x()), |bounds| {
                    (
                        pixel.min_x().max(bounds.min_x()),
                        pixel.max_x().min(bounds.max_x()),
                    )
                });
        if right <= left {
            return 0.0;
        }
        let domain = Domain {
            left,
            right,
            top,
            bottom,
        };
        let clips = &self.coverage.clips;
        let area =
            |shapes: &[&ConvexOutline]| convex_area(domain, &shapes.iter().copied().chain(clips));
        match &self.coverage.rule {
            CoverageRule::Inside(shape) => area(&[shape]),
            CoverageRule::Band { outer, inner } => {
                (area(&[outer]) - area(&[outer, inner])).max(0.0)
            }
            CoverageRule::Path { .. } => self
                .path_strips
                .iter()
                .flat_map(|strip| strip.inside.iter().map(move |&interval| (strip, interval)))
                .map(|(strip, interval)| {
                    let mut edges = Vec::new();
                    push_window(
                        &mut edges,
                        domain,
                        clips.iter(),
                        f64::midpoint(strip.top, strip.bottom),
                        Some(interval),
                    )
                    .map_or(0.0, |lefts| {
                        area_between(&edges, lefts, strip.top, strip.bottom)
                    })
                })
                .sum(),
            CoverageRule::Shadow { caster, params } => {
                let open = area(&[]);
                let shaded = match params.interior() {
                    ShadowInterior::Drawn => open,
                    ShadowInterior::Cut => (open - area(&[caster])).max(0.0),
                };
                let pixel = PixelRect::pixel(x, self.y);
                params.density_over_pixel(pixel) * shaded
            }
            CoverageRule::InsideClips => area(&[]),
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Domain {
    left: f64,
    right: f64,
    top: f64,
    bottom: f64,
}

fn convex_area<'outline>(
    domain: Domain,
    regions: &(impl Iterator<Item = &'outline ConvexOutline> + Clone),
) -> f64 {
    let Some(domain) = (regions.clone()).try_fold(domain, |domain, region| {
        let bounds = region.bounds();
        let clipped = Domain {
            left: domain.left.max(bounds.min_x()),
            right: domain.right.min(bounds.max_x()),
            top: domain.top.max(bounds.min_y()),
            bottom: domain.bottom.min(bounds.max_y()),
        };
        (clipped.right > clipped.left && clipped.bottom > clipped.top).then_some(clipped)
    }) else {
        return 0.0;
    };
    let events = strip_events(domain, regions.clone(), iter::empty());
    let mut edges = Vec::new();
    let mut area = 0.0;
    for strip in events.windows(2) {
        let (top, bottom) = (strip[0], strip[1]);
        edges.clear();
        if let Some(lefts) = push_window(
            &mut edges,
            domain,
            regions.clone(),
            f64::midpoint(top, bottom),
            None,
        ) {
            area += area_between(&edges, lefts, top, bottom);
        }
    }
    area
}

fn path_strips(
    segments: &[FlatSegment],
    rule: FillRule,
    (top, bottom): (f64, f64),
    clips: &[ConvexOutline],
) -> Vec<PathStrip> {
    let active: Vec<FlatSegment> = (segments.iter().copied())
        .filter(|segment| {
            let (low, high) = segment.y_range();
            low < high && high > top && low < bottom
        })
        .collect();
    if active.is_empty() {
        return Vec::new();
    }
    let path_events = (active.iter())
        .flat_map(|segment| [segment.start()[1], segment.end()[1]])
        .chain(active.iter().enumerate().flat_map(|(index, first)| {
            (active[index + 1..].iter()).filter_map(|second| first.intersection_y(*second))
        }));
    let domain = Domain {
        left: f64::NEG_INFINITY,
        right: f64::INFINITY,
        top,
        bottom,
    };
    let events = strip_events(domain, clips.iter(), path_events);
    let mut crossings: Vec<(f64, i32, OutlineEdge)> = Vec::new();
    events
        .windows(2)
        .map(|strip| {
            let (top, bottom) = (strip[0], strip[1]);
            let middle = f64::midpoint(top, bottom);
            crossings.clear();
            crossings.extend(active.iter().filter_map(|segment| {
                let (low, high) = segment.y_range();
                (low <= middle && middle < high).then(|| {
                    let edge = OutlineEdge::of_segment(*segment);
                    (edge.x_at(middle), segment.winding(), edge)
                })
            }));
            crossings.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut winding = 0;
            let inside = crossings
                .windows(2)
                .filter_map(|pair| {
                    winding += pair[0].1;
                    rule.is_inside(winding).then_some((pair[0].2, pair[1].2))
                })
                .collect();
            PathStrip {
                top,
                bottom,
                inside,
            }
        })
        .collect()
}

fn strip_events<'outline>(
    domain: Domain,
    regions: impl Iterator<Item = &'outline ConvexOutline>,
    extra: impl Iterator<Item = f64>,
) -> Vec<f64> {
    let (top, bottom) = (domain.top, domain.bottom);
    let mut events: Vec<f64> = [top, bottom]
        .into_iter()
        .chain(regions.flat_map(ConvexOutline::breaks))
        .chain(extra)
        .filter(|event| (top..=bottom).contains(event))
        .collect();
    events.sort_by(f64::total_cmp);
    events.dedup();
    events
}

fn push_window<'outline>(
    edges: &mut Vec<OutlineEdge>,
    domain: Domain,
    regions: impl Iterator<Item = &'outline ConvexOutline>,
    middle: f64,
    interval: Option<(OutlineEdge, OutlineEdge)>,
) -> Option<usize> {
    let spans = regions
        .map(|region| region.span_at(middle))
        .collect::<Option<Vec<(OutlineEdge, OutlineEdge)>>>()?;
    let spans: Vec<(OutlineEdge, OutlineEdge)> = (interval.into_iter())
        .chain(iter::once((
            OutlineEdge::vertical(domain.left),
            OutlineEdge::vertical(domain.right),
        )))
        .chain(spans)
        .collect();
    edges.extend(spans.iter().map(|span| span.0));
    edges.extend(spans.iter().map(|span| span.1));
    Some(spans.len())
}

fn area_between(edges: &[OutlineEdge], lefts: usize, from: f64, to: f64) -> f64 {
    let (left_edges, right_edges) = edges.split_at(lefts);
    let mut events = vec![from, to];
    for (index, edge) in edges.iter().enumerate() {
        for other in &edges[index + 1..] {
            edge.push_crossings(*other, from, to, &mut events);
        }
    }
    events.sort_by(f64::total_cmp);
    events.dedup();
    events
        .windows(2)
        .filter_map(|window| {
            let (top, bottom) = (window[0], window[1]);
            let middle = f64::midpoint(top, bottom);
            let by_position =
                |a: &&OutlineEdge, b: &&OutlineEdge| a.x_at(middle).total_cmp(&b.x_at(middle));
            let left = left_edges.iter().max_by(by_position)?;
            let right = right_edges.iter().min_by(by_position)?;
            (right.x_at(middle) > left.x_at(middle))
                .then(|| right.integral(top, bottom) - left.integral(top, bottom))
        })
        .sum()
}

#[cfg(test)]
mod tests;
