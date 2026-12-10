// SPDX-License-Identifier: GPL-3.0-only
use super::{PathMaskSpec, ShadowMaskPlan};
use crate::color::WorkingColor;
use crate::geometry::{AffineTransform, CornerRadii, CornerRadius, PixelRect, RoundedRect};
use crate::path::{FillRule, FlatSegment};
use crate::scalar::PositiveScalar;
use crate::shadow::{RoundedShadow, ShadowInterior, ShadowParameters};
use crate::shape::PathShape;
use crate::{DrawError, GlyphMaskPixels};
use half::f16;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;

fn hash_of<T: Hash>(value: &T) -> u64 {
    let mut hasher = DefaultHasher::new();
    value.hash(&mut hasher);
    hasher.finish()
}

fn triangle_at(offset_x: f64, offset_y: f64) -> Result<PathShape, DrawError> {
    let segments: Arc<[FlatSegment]> = Arc::from([
        FlatSegment::new([offset_x, offset_y], [offset_x + 12.0, offset_y + 4.0])?,
        FlatSegment::new(
            [offset_x + 12.0, offset_y + 4.0],
            [offset_x + 4.0, offset_y + 14.0],
        )?,
        FlatSegment::new([offset_x + 4.0, offset_y + 14.0], [offset_x, offset_y])?,
    ]);
    PathShape::of_segments(segments, FillRule::NonZero)?.ok_or(DrawError::GeometryOverflow)
}

#[test]
fn path_mask_keys_match_across_integer_offsets_and_signed_zero() -> Result<(), DrawError> {
    let positive_zero = triangle_at(0.0, 0.0)?;
    let negative_zero = triangle_at(-0.0, -0.0)?;
    let shifted_integer = triangle_at(24.0, -18.0)?;
    let shifted_fraction = triangle_at(24.25, -18.0)?;
    let positive_spec = PathMaskSpec::of(&positive_zero, 256).ok_or(DrawError::GeometryOverflow)?;
    let negative_spec = PathMaskSpec::of(&negative_zero, 256).ok_or(DrawError::GeometryOverflow)?;
    let integer_spec =
        PathMaskSpec::of(&shifted_integer, 256).ok_or(DrawError::GeometryOverflow)?;
    let fraction_spec =
        PathMaskSpec::of(&shifted_fraction, 256).ok_or(DrawError::GeometryOverflow)?;
    assert_eq!(positive_spec.key(), negative_spec.key());
    assert_eq!(hash_of(&positive_spec.key()), hash_of(&negative_spec.key()));
    assert_eq!(positive_spec.key(), integer_spec.key());
    assert_eq!(hash_of(&positive_spec.key()), hash_of(&integer_spec.key()));
    assert_ne!(positive_spec.key(), fraction_spec.key());
    Ok(())
}

#[test]
fn out_of_range_path_and_shadow_bounds_return_none_without_error() -> Result<(), DrawError> {
    let far_path = triangle_at(20_000.0, 20_000.0)?;
    assert!(PathMaskSpec::of(&far_path, 256).is_none());
    let far_shadow = RoundedShadow {
        caster: RoundedRect::new(
            PixelRect::from_edges(20_000.0, 20_000.0, 20_040.0, 20_040.0)?,
            CornerRadii::uniform(6.0)?,
        ),
        sigma: PositiveScalar::new(6.0)?,
        color: WorkingColor::from_srgb_u8(0, 0, 0, 128),
        interior: ShadowInterior::Drawn,
    };
    let (params, _caster) = ShadowParameters::lowered(&far_shadow, AffineTransform::IDENTITY)?;
    assert!(ShadowMaskPlan::of(&params, 512).is_none());
    Ok(())
}

#[test]
fn shadow_mask_rasterization_matches_direct_evaluation_for_symmetric_and_asymmetric_corners()
-> Result<(), DrawError> {
    let cases = [
        CornerRadii::uniform(12.0)?,
        CornerRadii::new(
            CornerRadius::elliptical(10.0, 6.0)?,
            CornerRadius::elliptical(10.0, 6.0)?,
            CornerRadius::elliptical(4.0, 14.0)?,
            CornerRadius::elliptical(4.0, 14.0)?,
        ),
        CornerRadii::new(
            CornerRadius::elliptical(10.0, 6.0)?,
            CornerRadius::elliptical(4.0, 14.0)?,
            CornerRadius::elliptical(4.0, 14.0)?,
            CornerRadius::elliptical(10.0, 6.0)?,
        ),
        CornerRadii::new(
            CornerRadius::elliptical(12.0, 8.0)?,
            CornerRadius::elliptical(6.0, 14.0)?,
            CornerRadius::elliptical(16.0, 4.0)?,
            CornerRadius::elliptical(2.0, 10.0)?,
        ),
    ];
    for radii in cases {
        let shadow = RoundedShadow {
            caster: RoundedRect::new(PixelRect::from_edges(10.25, 14.5, 58.25, 50.5)?, radii),
            sigma: PositiveScalar::new(24.0)?,
            color: WorkingColor::from_srgb_u8(0, 0, 0, 200),
            interior: ShadowInterior::Drawn,
        };
        let (params, _caster) = ShadowParameters::lowered(&shadow, AffineTransform::IDENTITY)?;
        let plan = ShadowMaskPlan::of(&params, 512).ok_or(DrawError::GeometryOverflow)?;
        let mask = plan.rasterize(&params)?;
        let GlyphMaskPixels::R16F(texels) = mask.pixels() else {
            return Err(DrawError::GeometryOverflow);
        };
        let width = mask.extent().width();
        let height = mask.extent().height();
        let half_width = params.pixel_half_width();
        let [origin_x, origin_y] = plan.origin();
        let [step_x, step_y] = plan.step().map(f64::from);
        for row_at in 0..height {
            let local_y = origin_y + f64::from(row_at) * step_y;
            let row = params.row(local_y, half_width);
            for column_at in 0..width {
                let local_x = origin_x + f64::from(column_at) * step_x;
                let expected = row.as_ref().map_or(0.0, |row| row.density(local_x));
                let index = usize::try_from(row_at * width + column_at)
                    .ok()
                    .ok_or(DrawError::GeometryOverflow)?;
                let actual = f16::from_bits(texels[index]).to_f64();
                assert!(
                    (actual - expected).abs() <= 1.0 / 2048.0,
                    "mismatch at ({column_at}, {row_at}): actual={actual} expected={expected}"
                );
            }
        }
    }
    Ok(())
}
