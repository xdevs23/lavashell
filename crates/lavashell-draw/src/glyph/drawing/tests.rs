// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::geometry::VectorPoint;
use crate::glyph::{GlyphFaceId, GlyphMaskKind, GlyphMasks, GlyphPositioning, GlyphRun};
use lavashell_error_chain::erased_failure::ErasedFailure;
use std::sync::Arc;

struct NoMasks;

impl GlyphMasks for NoMasks {
    fn outline(&self, _: &GlyphMaskKey) -> Result<Option<PathData>, ErasedFailure> {
        Ok(None)
    }
}

fn sample_shape(transform: AffineTransform) -> Result<GlyphsShape, DrawError> {
    let Some(face) = GlyphFaceId::next() else {
        return Err(DrawError::GeometryOverflow);
    };
    let size = PositiveScalar::new(14.0)?;
    let glyphs = (0_u32..5)
        .map(|glyph| {
            let x = f64::from(glyph) * 12.0 + 2.25;
            Ok(PositionedGlyph {
                glyph: RunGlyph { face, glyph, size },
                origin: VectorPoint::new(x, 20.0)?,
                ink: PixelRect::from_edges(x, 8.0, x + 8.0, 22.0)?,
            })
        })
        .collect::<Result<Vec<_>, DrawError>>()?;
    let Some(run) = GlyphRun::new(
        glyphs,
        GlyphPositioning::QuarterPixel,
        GlyphMaskKind::Grayscale,
        Arc::new(NoMasks),
    )?
    else {
        return Err(DrawError::GeometryOverflow);
    };
    GlyphsShape::new(&Arc::new(run), transform)
}

fn per_glyph_culled(shape: &GlyphsShape, area: PixelRect) -> Result<Vec<GlyphDrawing>, DrawError> {
    let scale = uniform_scale(shape.transform);
    (shape.run().glyphs().iter())
        .zip(shape.reach_of_each_glyph())
        .filter_map(|(glyph, reach)| match reach {
            Ok(reach) if !reach.overlaps(area) => None,
            Ok(_) => Some(shape.drawing_of(glyph, scale)),
            Err(error) => Some(Err(error)),
        })
        .collect()
}

#[test]
fn drawings_within_matches_per_glyph_culling_when_entirely_within_and_when_partially_clipped()
-> Result<(), DrawError> {
    let transforms = [
        AffineTransform::IDENTITY,
        AffineTransform::translation(10.5, 4.25)?.concat(AffineTransform::scale(2.0, 2.0)?)?,
        AffineTransform::new([1.0, 0.0, -0.25, 1.0, 6.0, 3.0])?,
    ];
    for transform in transforms {
        let shape = sample_shape(transform)?;
        let enclosing = shape.bounds().grown(NonNegativeScalar::new(4.0)?)?;
        let exact = shape.bounds();
        let partial = PixelRect::from_edges(
            exact.min_x() + 15.0,
            exact.min_y(),
            exact.max_x() - 15.0,
            exact.max_y(),
        )?;
        let outside = PixelRect::from_edges(
            exact.max_x() + 50.0,
            exact.max_y() + 50.0,
            exact.max_x() + 80.0,
            exact.max_y() + 80.0,
        )?;
        assert!(shape.entirely_within(enclosing));
        assert!(shape.entirely_within(exact));
        assert!(!shape.entirely_within(partial));
        assert!(!shape.entirely_within(outside));
        for area in [enclosing, exact, partial, outside] {
            let actual: Vec<_> = shape.drawings_within(area).collect::<Result<_, _>>()?;
            let expected = per_glyph_culled(&shape, area)?;
            assert_eq!(actual, expected);
        }
    }
    Ok(())
}
