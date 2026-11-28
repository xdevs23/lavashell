// SPDX-License-Identifier: GPL-3.0-only
use crate::DrawError;
use crate::geometry::{
    AffineTransform, EllipseRadii, NormalizedCornerRadii, PixelRect, RoundedRect,
};
use crate::path::{FillRule, FlatSegment};
use std::sync::Arc;

const CORNER_DIRECTIONS: [((f64, f64), (f64, f64)); 4] = [
    ((-1.0, 0.0), (0.0, -1.0)),
    ((0.0, -1.0), (1.0, 0.0)),
    ((1.0, 0.0), (0.0, 1.0)),
    ((0.0, 1.0), (-1.0, 0.0)),
];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DeviceCorner {
    center: (f64, f64),
    start: (f64, f64),
    end: (f64, f64),
    slope: f64,
    width: f64,
    reach: f64,
}

impl DeviceCorner {
    fn new(
        transform: AffineTransform,
        center: (f64, f64),
        radii: EllipseRadii,
        corner: usize,
    ) -> Self {
        let [[a, b], [c, d]] = transform.linear();
        let map = |(x, y): (f64, f64)| (a * x + b * y, c * x + d * y);
        let (start_direction, end_direction) = CORNER_DIRECTIONS[corner];
        let start = map((radii.x() * start_direction.0, radii.y() * start_direction.1));
        let end = map((radii.x() * end_direction.0, radii.y() * end_direction.1));
        let reach = libm::hypot(start.1, end.1);
        let (slope, width) = if radii.is_round() && reach > 0.0 {
            let (start_share, end_share) = (start.1 / reach, end.1 / reach);
            (
                (start.0 * start_share + end.0 * end_share) / reach,
                (start.0 * end_share - end.0 * start_share).abs() / reach,
            )
        } else {
            (0.0, 0.0)
        };
        Self {
            center: transform.apply(center.0, center.1),
            start,
            end,
            slope,
            width,
            reach,
        }
    }

    #[must_use]
    pub const fn center(self) -> (f64, f64) {
        self.center
    }

    #[must_use]
    pub const fn slope(self) -> f64 {
        self.slope
    }

    #[must_use]
    pub const fn width(self) -> f64 {
        self.width
    }

    #[must_use]
    pub const fn reach(self) -> f64 {
        self.reach
    }

    #[must_use]
    pub fn is_round(self) -> bool {
        self.width > 0.0 && self.reach > 0.0
    }

    pub(crate) const fn start_vector(self) -> (f64, f64) {
        self.start
    }

    pub(crate) const fn end_vector(self) -> (f64, f64) {
        self.end
    }

    pub(crate) fn start_point(self) -> (f64, f64) {
        (self.center.0 + self.start.0, self.center.1 + self.start.1)
    }

    pub(crate) fn end_point(self) -> (f64, f64) {
        (self.center.0 + self.end.0, self.center.1 + self.end.1)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RoundedRectShape {
    rect: PixelRect,
    radii: NormalizedCornerRadii,
    transform: AffineTransform,
    bounds: PixelRect,
    corners: [DeviceCorner; 4],
}

impl RoundedRectShape {
    pub fn new(shape: RoundedRect, transform: AffineTransform) -> Result<Self, DrawError> {
        let rect = shape.rect;
        let radii = shape.radii.normalized_for(rect);
        let [top_left, top_right, bottom_right, bottom_left] = radii.clockwise_from_top_left();
        let centers = [
            (rect.min_x() + top_left.x(), rect.min_y() + top_left.y()),
            (rect.max_x() - top_right.x(), rect.min_y() + top_right.y()),
            (
                rect.max_x() - bottom_right.x(),
                rect.max_y() - bottom_right.y(),
            ),
            (
                rect.min_x() + bottom_left.x(),
                rect.max_y() - bottom_left.y(),
            ),
        ];
        let corner_radii = radii.clockwise_from_top_left();
        Ok(Self {
            rect,
            radii,
            transform,
            bounds: transform.transform_rect_bounds(rect)?,
            corners: std::array::from_fn(|corner| {
                DeviceCorner::new(transform, centers[corner], corner_radii[corner], corner)
            }),
        })
    }

    #[must_use]
    pub const fn rect(&self) -> PixelRect {
        self.rect
    }

    #[must_use]
    pub const fn radii(&self) -> NormalizedCornerRadii {
        self.radii
    }

    #[must_use]
    pub const fn transform(&self) -> AffineTransform {
        self.transform
    }

    #[must_use]
    pub const fn bounds(&self) -> PixelRect {
        self.bounds
    }

    #[must_use]
    pub const fn device_corners(&self) -> [DeviceCorner; 4] {
        self.corners
    }

    #[must_use]
    pub fn equals_its_bounds(&self) -> bool {
        self.transform.is_axis_aligned() && self.radii.are_sharp()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct PathShape {
    segments: Arc<[FlatSegment]>,
    rule: FillRule,
    bounds: PixelRect,
}

impl PathShape {
    pub(crate) fn of_segments(
        segments: Arc<[FlatSegment]>,
        rule: FillRule,
    ) -> Result<Option<Self>, DrawError> {
        if segments.is_empty() {
            return Ok(None);
        }
        let bounds = PixelRect::bounding(
            (segments.iter())
                .flat_map(|segment| [segment.start(), segment.end()].map(|[x, y]| (x, y))),
        )?;
        Ok(Some(Self {
            segments,
            rule,
            bounds,
        }))
    }

    #[must_use]
    pub fn segments(&self) -> &[FlatSegment] {
        &self.segments
    }

    pub(crate) fn shared_segments(&self) -> Arc<[FlatSegment]> {
        Arc::clone(&self.segments)
    }

    #[must_use]
    pub const fn rule(&self) -> FillRule {
        self.rule
    }

    #[must_use]
    pub const fn bounds(&self) -> PixelRect {
        self.bounds
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ShapeId(usize);

#[derive(Clone, Copy, Debug)]
pub struct ClipStack {
    bounds: PixelRect,
    first: usize,
    end: usize,
}

impl PartialEq for ClipStack {
    fn eq(&self, other: &Self) -> bool {
        (self.first, self.end) == (other.first, other.end)
    }
}

impl Eq for ClipStack {}

impl std::hash::Hash for ClipStack {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        (self.first, self.end).hash(state);
    }
}

impl ClipStack {
    #[must_use]
    pub const fn bounds(&self) -> PixelRect {
        self.bounds
    }

    pub fn shape_ids(self) -> impl ExactSizeIterator<Item = ShapeId> {
        (self.first..self.end).map(ShapeId)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ShapeArena {
    shapes: Vec<RoundedRectShape>,
}

impl ShapeArena {
    pub(crate) fn clear(&mut self) {
        self.shapes.clear();
    }

    pub fn push(&mut self, shape: RoundedRectShape) -> ShapeId {
        self.shapes.push(shape);
        ShapeId(self.shapes.len() - 1)
    }

    #[must_use]
    pub fn shape(&self, id: ShapeId) -> &RoundedRectShape {
        &self.shapes[id.0]
    }

    #[must_use]
    pub fn clip_shapes(&self, clip: ClipStack) -> &[RoundedRectShape] {
        &self.shapes[clip.first..clip.end]
    }

    pub fn clip_within(
        &mut self,
        outer: Option<ClipStack>,
        shape: RoundedRectShape,
    ) -> Option<ClipStack> {
        let bounds = match outer {
            Some(outer) => outer.bounds.intersect(shape.bounds())?,
            None => shape.bounds(),
        };
        let first = self.shapes.len();
        if let Some(outer) = outer {
            self.shapes.extend_from_within(outer.first..outer.end);
        }
        if !shape.equals_its_bounds() {
            self.shapes.push(shape);
        }
        Some(ClipStack {
            bounds,
            first,
            end: self.shapes.len(),
        })
    }
}
