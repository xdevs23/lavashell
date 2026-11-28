// SPDX-License-Identifier: GPL-3.0-only
use crate::DrawError;
use crate::blend::BlendMode;
use crate::color::WorkingPixel;
use crate::geometry::{AffineTransform, PixelRect};
use crate::paint::{Brush, Paint};
use crate::path::{FlatSegment, PathData, flatten_path};
use crate::scalar::UnitInterval;
use crate::scene::PrimitiveCommand;
use crate::shadow::ShadowParameters;
use crate::shape::{ClipStack, PathShape, RoundedRectShape, ShapeArena, ShapeId};
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq)]
pub enum PrimitiveShape {
    RoundedRect(ShapeId),
    Band {
        outer: ShapeId,
        inner: ShapeId,
    },
    Path(PathShape),
    Shadow {
        caster: ShapeId,
        params: ShadowParameters,
    },
}

#[derive(Clone, Copy, Debug)]
pub struct LoweringScope {
    pub transform: AffineTransform,
    pub clip: Option<ClipStack>,
}

impl LoweringScope {
    pub const ROOT: Self = Self {
        transform: AffineTransform::IDENTITY,
        clip: None,
    };
}

#[derive(Debug, Default)]
pub struct PathCache {
    entries: HashMap<(usize, [u64; 6]), CachedPath>,
}

#[derive(Debug)]
struct CachedPath {
    _keeps_the_address_unique: Arc<PathData>,
    segments: Arc<[FlatSegment]>,
    used: bool,
}

impl PathCache {
    fn segments(
        &mut self,
        path: &Arc<PathData>,
        transform: AffineTransform,
    ) -> Result<Arc<[FlatSegment]>, DrawError> {
        let key = (
            Arc::as_ptr(path).addr(),
            transform.matrix().map(f64::to_bits),
        );
        if let Some(cached) = self.entries.get_mut(&key) {
            cached.used = true;
            return Ok(Arc::clone(&cached.segments));
        }
        let segments: Arc<[FlatSegment]> = flatten_path(path, transform)?.into();
        let _replaced_nothing = self.entries.insert(
            key,
            CachedPath {
                _keeps_the_address_unique: Arc::clone(path),
                segments: Arc::clone(&segments),
                used: true,
            },
        );
        Ok(segments)
    }

    pub(crate) fn forget_unused(&mut self) {
        self.entries
            .retain(|_key, cached| std::mem::take(&mut cached.used));
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct PrimitiveOp {
    shape: PrimitiveShape,
    paint: Paint,
    paint_from_device: AffineTransform,
    clip: Option<ClipStack>,
    group_opacity: Option<UnitInterval>,
    bounds: PixelRect,
}

impl PrimitiveOp {
    pub fn lower(
        command: &PrimitiveCommand,
        scope: LoweringScope,
        shapes: &mut ShapeArena,
        paths: &mut PathCache,
    ) -> Result<Option<Self>, DrawError> {
        Self::lowered(command, scope, shapes, paths).map_err(DrawError::lowering(command.kind()))
    }

    fn lowered(
        command: &PrimitiveCommand,
        scope: LoweringScope,
        shapes: &mut ShapeArena,
        paths: &mut PathCache,
    ) -> Result<Option<Self>, DrawError> {
        let transform = scope.transform;
        let (shape, paint, bounds) = match command {
            PrimitiveCommand::FillRoundedRect { shape, paint } => {
                let shape = RoundedRectShape::new(*shape, transform)?;
                (
                    PrimitiveShape::RoundedRect(shapes.push(shape)),
                    paint.clone(),
                    shape.bounds(),
                )
            }
            PrimitiveCommand::FillBand {
                outer,
                inner,
                paint,
            } => {
                let outer = RoundedRectShape::new(*outer, transform)?;
                let inner = RoundedRectShape::new(*inner, transform)?;
                let shape = PrimitiveShape::Band {
                    outer: shapes.push(outer),
                    inner: shapes.push(inner),
                };
                (shape, paint.clone(), outer.bounds())
            }
            PrimitiveCommand::FillPath { path, rule, paint } => {
                let Some(path) = PathShape::of_segments(paths.segments(path, transform)?, *rule)?
                else {
                    return Ok(None);
                };
                let bounds = path.bounds();
                (PrimitiveShape::Path(path), paint.clone(), bounds)
            }
            PrimitiveCommand::RoundedShadow(shadow) => {
                let (params, caster) = ShadowParameters::lowered(shadow, transform)?;
                let shape = PrimitiveShape::Shadow {
                    caster: shapes.push(caster),
                    params,
                };
                (shape, Paint::solid(shadow.color), params.bounds())
            }
        };
        let paint_from_device = match paint.brush {
            Brush::Solid(_) => AffineTransform::IDENTITY,
            Brush::Gradient(_) => transform.inverse()?,
        };
        Ok(Some(Self {
            shape,
            paint,
            paint_from_device,
            clip: scope.clip,
            group_opacity: None,
            bounds,
        }))
    }

    pub(crate) fn folded_into_group(self, opacity: UnitInterval) -> Self {
        Self {
            group_opacity: Some(opacity),
            ..self
        }
    }

    #[must_use]
    pub const fn shape(&self) -> &PrimitiveShape {
        &self.shape
    }

    #[must_use]
    pub const fn paint(&self) -> &Paint {
        &self.paint
    }

    #[must_use]
    pub const fn paint_from_device(&self) -> AffineTransform {
        self.paint_from_device
    }

    #[must_use]
    pub const fn clip(&self) -> Option<ClipStack> {
        self.clip
    }

    #[must_use]
    pub const fn group_opacity(&self) -> Option<UnitInterval> {
        self.group_opacity
    }

    #[must_use]
    pub const fn blend(&self) -> BlendMode {
        self.paint.blend
    }

    #[must_use]
    pub const fn bounds(&self) -> PixelRect {
        self.bounds
    }

    #[must_use]
    pub fn visible_bounds(&self) -> Option<PixelRect> {
        match self.clip {
            Some(clip) => self.bounds.intersect(clip.bounds()),
            None => (!self.bounds.is_empty()).then_some(self.bounds),
        }
    }

    #[must_use]
    pub fn sample(&self, x: f64, y: f64) -> WorkingPixel {
        self.paint.brush.sample(x, y, self.paint_from_device)
    }

    #[must_use]
    pub fn blend_over(
        &self,
        source: WorkingPixel,
        destination: WorkingPixel,
        coverage: f64,
    ) -> WorkingPixel {
        let blend = self.paint.blend;
        match self.group_opacity {
            None => blend.apply(source, destination, coverage),
            Some(opacity) => BlendMode::SrcOver.apply_full(
                blend.apply(source, WorkingPixel::TRANSPARENT, coverage) * opacity.get(),
                destination,
            ),
        }
    }
}
