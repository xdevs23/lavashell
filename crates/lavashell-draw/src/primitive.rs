// SPDX-License-Identifier: GPL-3.0-only
use crate::DrawError;
use crate::blend::BlendMode;
use crate::color::WorkingPixel;
use crate::geometry::{AffineTransform, PixelExtent, PixelRect, RoundedRect};
use crate::glyph::GlyphsShape;
use crate::image_brush::ImageBrush;
use crate::paint::{Brush, Paint};
use crate::path::{FillRule, FlatSegment, PathData, flatten_path};
use crate::placement::Placement;
use crate::program::PlacedProgramCall;
use crate::scalar::UnitInterval;
use crate::scene::PrimitiveCommand;
use crate::shadow::ShadowParameters;
use crate::shape::{ClipStack, FieldShape, PathShape, RoundedRectShape, ShapeArena, ShapeId};
use crate::stroke::{Stroke, StrokeKey};
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq)]
pub enum PrimitiveShape {
    RoundedRect(ShapeId),
    Band {
        outer: ShapeId,
        inner: ShapeId,
    },
    Field(FieldShape),
    Path(PathShape),
    Shadow {
        caster: ShapeId,
        params: ShadowParameters,
    },
    Glyphs(GlyphsShape),
}

#[derive(Clone, Debug, PartialEq)]
pub enum PrimitivePaint {
    Brushed(Paint),
    Image(Arc<ImageBrush>),
    Program(PlacedProgramCall),
}

impl PrimitivePaint {
    #[must_use]
    pub const fn blend(&self) -> BlendMode {
        match self {
            Self::Brushed(paint) => paint.blend,
            Self::Image(_) => BlendMode::SrcOver,
            Self::Program(call) => call.read().blend(),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct LoweringScope {
    pub transform: AffineTransform,
    pub clip: Option<ClipStack>,
    pub leaf: Option<Placement>,
}

impl LoweringScope {
    pub const ROOT: Self = Self {
        transform: AffineTransform::IDENTITY,
        clip: None,
        leaf: None,
    };

    pub fn entering_leaf(self) -> Result<Self, DrawError> {
        if self.leaf.is_some() {
            return Ok(self);
        }
        let (placement, transform) = Placement::of_leaf(self.transform, self.clip)?;
        Ok(Self {
            transform,
            clip: None,
            leaf: Some(placement),
        })
    }

    #[must_use]
    pub fn unclipped(self) -> Self {
        Self {
            clip: None,
            leaf: self.leaf.map(Placement::without_clip),
            ..self
        }
    }

    #[must_use]
    pub fn placement(self) -> Placement {
        self.leaf.unwrap_or(Placement::ROOT)
    }

    #[must_use]
    pub fn visible_within(self, scissor: PixelRect) -> Option<PixelRect> {
        let placement = self.placement();
        let local = (self.clip)
            .and_then(|clip| clip.bounds())
            .map(|bounds| placement.device_rect(bounds));
        let outer = placement.clip().and_then(|clip| clip.bounds());
        (local.into_iter().chain(outer)).try_fold(scissor, PixelRect::intersect)
    }
}

#[derive(Debug, Default)]
pub struct PathCache {
    entries: HashMap<PathKey, CachedPath>,
}

#[derive(Debug, PartialEq, Eq, Hash)]
struct PathKey {
    path: usize,
    transform: [u64; 6],
    stroke: Option<StrokeKey>,
}

#[derive(Debug)]
struct CachedPath {
    _keeps_the_address_unique: Arc<PathData>,
    segments: Arc<[FlatSegment]>,
    used: bool,
}

impl PathCache {
    pub(crate) fn segments(
        &mut self,
        path: &Arc<PathData>,
        transform: AffineTransform,
    ) -> Result<Arc<[FlatSegment]>, DrawError> {
        self.cached(path, None, transform)
    }

    fn stroked_segments(
        &mut self,
        path: &Arc<PathData>,
        stroke: Stroke,
        transform: AffineTransform,
    ) -> Result<Arc<[FlatSegment]>, DrawError> {
        self.cached(path, Some(stroke), transform)
    }

    fn cached(
        &mut self,
        path: &Arc<PathData>,
        stroke: Option<Stroke>,
        transform: AffineTransform,
    ) -> Result<Arc<[FlatSegment]>, DrawError> {
        let key = PathKey {
            path: Arc::as_ptr(path).addr(),
            transform: transform.matrix().map(f64::to_bits),
            stroke: stroke.map(Stroke::key),
        };
        if let Some(cached) = self.entries.get_mut(&key) {
            cached.used = true;
            return Ok(Arc::clone(&cached.segments));
        }
        let segments: Arc<[FlatSegment]> = match stroke {
            None => flatten_path(path, transform)?,
            Some(stroke) => flatten_path(&stroke.outline_of(path, transform)?, transform)?,
        }
        .into();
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
    paint: PrimitivePaint,
    paint_from_local: AffineTransform,
    clip: Option<ClipStack>,
    placement: Placement,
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
        let lowered = match command {
            PrimitiveCommand::FillRoundedRect { shape, paint } => {
                Some(LoweredShape::of_rounded_rect(
                    *shape,
                    PrimitivePaint::Brushed(paint.clone()),
                    transform,
                    shapes,
                )?)
            }
            PrimitiveCommand::FillBand {
                outer,
                inner,
                paint,
            } => Some(LoweredShape::of_band(
                [*outer, *inner],
                paint,
                transform,
                shapes,
            )?),
            PrimitiveCommand::FillField { field, area, paint } => {
                FieldShape::lowered(field, *area, transform, shapes)?.map(|field| LoweredShape {
                    bounds: field.bounds(),
                    shape: PrimitiveShape::Field(field),
                    paint: PrimitivePaint::Brushed(paint.clone()),
                })
            }
            PrimitiveCommand::FillPath { path, rule, paint } => {
                LoweredShape::of_path(paths.segments(path, transform)?, *rule, paint)?
            }
            PrimitiveCommand::StrokePath {
                path,
                stroke,
                paint,
            } => LoweredShape::of_path(
                paths.stroked_segments(path, *stroke, transform)?,
                FillRule::NonZero,
                paint,
            )?,
            PrimitiveCommand::RoundedShadow(shadow) => {
                let (params, caster) = ShadowParameters::lowered(shadow, transform)?;
                Some(LoweredShape {
                    shape: PrimitiveShape::Shadow {
                        caster: shapes.push(caster),
                        params,
                    },
                    paint: PrimitivePaint::Brushed(Paint::solid(shadow.color)),
                    bounds: params.bounds(),
                })
            }
            PrimitiveCommand::DrawImage(brush) => Some(LoweredShape::of_rounded_rect(
                RoundedRect::sharp(brush.destination),
                PrimitivePaint::Image(Arc::clone(brush)),
                transform,
                shapes,
            )?),
            PrimitiveCommand::DrawGlyphs { run, paint } => {
                let glyphs = GlyphsShape::new(run, transform)?;
                Some(LoweredShape {
                    bounds: glyphs.bounds(),
                    shape: PrimitiveShape::Glyphs(glyphs),
                    paint: PrimitivePaint::Brushed(paint.clone()),
                })
            }
            PrimitiveCommand::RunProgram { region, call } => Some(LoweredShape::of_rounded_rect(
                *region,
                PrimitivePaint::Program(call.placed(transform)?),
                transform,
                shapes,
            )?),
        };
        let Some(LoweredShape {
            shape,
            paint,
            bounds,
        }) = lowered
        else {
            return Ok(None);
        };
        let paint_from_local = match paint {
            PrimitivePaint::Brushed(Paint {
                brush: Brush::Solid(_),
                ..
            }) => AffineTransform::IDENTITY,
            PrimitivePaint::Brushed(_) | PrimitivePaint::Image(_) | PrimitivePaint::Program(_) => {
                transform.inverse()?
            }
        };
        Ok(Some(Self {
            shape,
            paint,
            paint_from_local,
            clip: scope.clip,
            placement: scope.placement(),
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
    pub const fn paint(&self) -> &PrimitivePaint {
        &self.paint
    }

    #[must_use]
    pub const fn paint_from_local(&self) -> AffineTransform {
        self.paint_from_local
    }

    pub fn paint_from_device(&self) -> Result<AffineTransform, DrawError> {
        let [x, y] = self.placement.offset().map(f64::from);
        (self.paint_from_local).concat(AffineTransform::translation(-x, -y)?)
    }

    #[must_use]
    pub const fn clip(&self) -> Option<ClipStack> {
        self.clip
    }

    #[must_use]
    pub const fn placement(&self) -> Placement {
        self.placement
    }

    #[must_use]
    pub const fn group_opacity(&self) -> Option<UnitInterval> {
        self.group_opacity
    }

    #[must_use]
    pub const fn blend(&self) -> BlendMode {
        self.paint.blend()
    }

    #[must_use]
    pub const fn bounds(&self) -> PixelRect {
        self.bounds
    }

    #[must_use]
    pub fn visible_local_bounds(&self) -> Option<PixelRect> {
        match self.clip.and_then(|clip| clip.bounds()) {
            Some(bounds) => self.bounds.intersect(bounds),
            None => (!self.bounds.is_empty()).then_some(self.bounds),
        }
    }

    #[must_use]
    pub fn visible_bounds(&self) -> Option<PixelRect> {
        self.placement.visible(self.visible_local_bounds()?)
    }

    pub(crate) fn needed_before(
        &self,
        needed: PixelRect,
        scissor: PixelRect,
        extent: PixelExtent,
    ) -> Result<PixelRect, DrawError> {
        let PrimitivePaint::Program(call) = &self.paint else {
            return Ok(needed);
        };
        let Some(reach) = call.read().destination_reach(extent)? else {
            return Ok(needed);
        };
        let written = (self.visible_bounds())
            .and_then(|bounds| bounds.intersect(scissor))
            .and_then(|bounds| bounds.intersect(needed));
        match written {
            Some(written) => Ok(needed.union(written.grown_within(reach, extent)?)),
            None => Ok(needed),
        }
    }

    #[must_use]
    pub fn blend_over(
        &self,
        source: WorkingPixel,
        destination: WorkingPixel,
        coverage: UnitInterval,
    ) -> WorkingPixel {
        let blend = self.paint.blend();
        let coverage = coverage.get();
        match self.group_opacity {
            None => blend.apply(source, destination, coverage),
            Some(opacity) => BlendMode::SrcOver.apply_full(
                blend.apply(source, WorkingPixel::TRANSPARENT, coverage) * opacity.get(),
                destination,
            ),
        }
    }
}

struct LoweredShape {
    shape: PrimitiveShape,
    paint: PrimitivePaint,
    bounds: PixelRect,
}

impl LoweredShape {
    fn of_rounded_rect(
        shape: RoundedRect,
        paint: PrimitivePaint,
        transform: AffineTransform,
        shapes: &mut ShapeArena,
    ) -> Result<Self, DrawError> {
        let shape = RoundedRectShape::new(shape, transform)?;
        Ok(Self {
            shape: PrimitiveShape::RoundedRect(shapes.push(shape)),
            paint,
            bounds: shape.bounds(),
        })
    }

    fn of_band(
        [outer, inner]: [RoundedRect; 2],
        paint: &Paint,
        transform: AffineTransform,
        shapes: &mut ShapeArena,
    ) -> Result<Self, DrawError> {
        let outer = RoundedRectShape::new(outer, transform)?;
        let inner = RoundedRectShape::new(inner, transform)?;
        Ok(Self {
            shape: PrimitiveShape::Band {
                outer: shapes.push(outer),
                inner: shapes.push(inner),
            },
            paint: PrimitivePaint::Brushed(paint.clone()),
            bounds: outer.bounds(),
        })
    }

    fn of_path(
        segments: Arc<[FlatSegment]>,
        rule: FillRule,
        paint: &Paint,
    ) -> Result<Option<Self>, DrawError> {
        Ok(PathShape::of_segments(segments, rule)?.map(|path| Self {
            bounds: path.bounds(),
            shape: PrimitiveShape::Path(path),
            paint: PrimitivePaint::Brushed(paint.clone()),
        }))
    }
}
