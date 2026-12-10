// SPDX-License-Identifier: GPL-3.0-only
use crate::DrawError;
use crate::geometry::{AffineTransform, PixelRect};
use crate::path::{FillRule, FlatSegment};
use crate::scalar::require_finite;
use std::sync::{Arc, OnceLock};

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct CanonicalPath {
    segments: Arc<[FlatSegment]>,
    bounds: PixelRect,
    to_device: AffineTransform,
}

impl CanonicalPath {
    pub(crate) const fn new(
        segments: Arc<[FlatSegment]>,
        bounds: PixelRect,
        to_device: AffineTransform,
    ) -> Self {
        Self {
            segments,
            bounds,
            to_device,
        }
    }

    #[must_use]
    pub(crate) const fn shared_segments(&self) -> &Arc<[FlatSegment]> {
        &self.segments
    }

    #[must_use]
    pub(crate) const fn bounds(&self) -> PixelRect {
        self.bounds
    }

    #[must_use]
    pub(crate) const fn to_device(&self) -> AffineTransform {
        self.to_device
    }
}

#[derive(Clone, Debug)]
enum PathGeometry {
    Exact(Arc<[FlatSegment]>),
    Transformed {
        canonical: CanonicalPath,
        materialized: Arc<OnceLock<Arc<[FlatSegment]>>>,
    },
}

#[derive(Clone, Debug)]
pub struct PathShape {
    geometry: PathGeometry,
    rule: FillRule,
    bounds: PixelRect,
}

impl PartialEq for PathShape {
    fn eq(&self, other: &Self) -> bool {
        if self.rule != other.rule || self.bounds != other.bounds {
            return false;
        }
        match (&self.geometry, &other.geometry) {
            (PathGeometry::Exact(left), PathGeometry::Exact(right)) => left == right,
            (
                PathGeometry::Transformed {
                    canonical: left, ..
                },
                PathGeometry::Transformed {
                    canonical: right, ..
                },
            ) => left == right,
            (PathGeometry::Exact(..), PathGeometry::Transformed { .. })
            | (PathGeometry::Transformed { .. }, PathGeometry::Exact(..)) => false,
        }
    }
}

pub(crate) fn validated_transformed_bounds(
    segments: &[FlatSegment],
    to_device: AffineTransform,
) -> Result<Option<PixelRect>, DrawError> {
    if segments.is_empty() {
        return Ok(None);
    }
    let mut has_non_degenerate = false;
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for segment in segments {
        let [sx, sy] = segment.start();
        let [ex, ey] = segment.end();
        let (x0, y0) = to_device.apply(sx, sy);
        let (x1, y1) = to_device.apply(ex, ey);
        require_finite([x0, y0, x1, y1]).map_err(|_not_finite| DrawError::GeometryOverflow)?;
        if (x0, y0) != (x1, y1) {
            has_non_degenerate = true;
            min_x = min_x.min(x0).min(x1);
            min_y = min_y.min(y0).min(y1);
            max_x = max_x.max(x0).max(x1);
            max_y = max_y.max(y0).max(y1);
        }
    }
    if !has_non_degenerate {
        return Ok(None);
    }
    PixelRect::from_edges(min_x, min_y, max_x, max_y).map(Some)
}

fn transform_validated_segments(
    segments: &[FlatSegment],
    transform: AffineTransform,
) -> Arc<[FlatSegment]> {
    let mut transformed = Vec::with_capacity(segments.len());
    for segment in segments {
        let [sx, sy] = segment.start();
        let [ex, ey] = segment.end();
        let (x0, y0) = transform.apply(sx, sy);
        let (x1, y1) = transform.apply(ex, ey);
        if (x0, y0) != (x1, y1) {
            transformed.push(FlatSegment::from_finite([x0, y0], [x1, y1]));
        }
    }
    transformed.into()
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
            geometry: PathGeometry::Exact(segments),
            rule,
            bounds,
        }))
    }

    pub(crate) const fn from_validated_canonical(
        canonical: CanonicalPath,
        materialized: Arc<OnceLock<Arc<[FlatSegment]>>>,
        bounds: PixelRect,
        rule: FillRule,
    ) -> Self {
        Self {
            geometry: PathGeometry::Transformed {
                canonical,
                materialized,
            },
            rule,
            bounds,
        }
    }

    #[must_use]
    pub(crate) const fn canonical_path(&self) -> Option<&CanonicalPath> {
        match &self.geometry {
            PathGeometry::Exact(..) => None,
            PathGeometry::Transformed { canonical, .. } => Some(canonical),
        }
    }

    #[must_use]
    pub fn segments(&self) -> &[FlatSegment] {
        self.shared_segments()
    }

    #[must_use]
    pub fn shared_segments(&self) -> &Arc<[FlatSegment]> {
        match &self.geometry {
            PathGeometry::Exact(segments) => segments,
            PathGeometry::Transformed {
                canonical,
                materialized,
            } => materialized.get_or_init(|| {
                transform_validated_segments(&canonical.segments, canonical.to_device)
            }),
        }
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
