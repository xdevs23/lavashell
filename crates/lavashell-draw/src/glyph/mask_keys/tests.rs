// SPDX-License-Identifier: GPL-3.0-only
use super::{PathMaskMode, PathMaskSpec, ShadowMaskPlan};
use crate::blend::BlendMode;
use crate::color::WorkingColor;
use crate::geometry::{AffineTransform, CornerRadii, CornerRadius, PixelRect, RoundedRect};
use crate::path::{FillRule, FlatSegment};
use crate::scalar::PositiveScalar;
use crate::shadow::{RoundedShadow, ShadowInterior, ShadowParameters};
use crate::shape::{CanonicalGeometry, CanonicalPath, PathShape};
use crate::{DrawError, GlyphMaskPixels};
use half::f16;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::{Arc, OnceLock};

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
fn canonical_rotated_path_masks_share_one_padded_zero_bordered_key_across_angles()
-> Result<(), DrawError> {
    let base = triangle_at(2.0, 3.0)?;
    let segments = Arc::clone(base.shared_segments());
    let geometry = CanonicalGeometry::from_segments(Arc::clone(&segments))?
        .ok_or(DrawError::GeometryOverflow)?;
    let specs: Vec<_> = [0.37, 1.2, 2.5]
        .into_iter()
        .map(|angle| {
            let to_device = AffineTransform::translation(20.0 + angle, 15.0)?
                .concat(AffineTransform::rotation(angle)?)?;
            let transformed_bounds = geometry
                .transformed_bounds(to_device)?
                .ok_or(DrawError::GeometryOverflow)?;
            let shape = PathShape::from_validated_canonical(
                CanonicalPath::new(Arc::clone(&geometry), to_device),
                Arc::new(OnceLock::new()),
                transformed_bounds,
                FillRule::NonZero,
            );
            PathMaskSpec::of(&shape, 256).ok_or(DrawError::GeometryOverflow)
        })
        .collect::<Result<_, _>>()?;
    for spec in &specs {
        assert!(matches!(spec.mode(), PathMaskMode::Affine { .. }));
        assert_eq!(spec.key(), specs[0].key());
        assert_eq!(hash_of(&spec.key()), hash_of(&specs[0].key()));
    }
    let mask = specs[0].rasterize()?.ok_or(DrawError::GeometryOverflow)?;
    let GlyphMaskPixels::R16F(texels) = mask.pixels() else {
        return Err(DrawError::GeometryOverflow);
    };
    let width = usize::try_from(mask.extent().width())
        .ok()
        .ok_or(DrawError::GeometryOverflow)?;
    let height = usize::try_from(mask.extent().height())
        .ok()
        .ok_or(DrawError::GeometryOverflow)?;
    for x in 0..width {
        assert_eq!(texels[x], 0);
        assert_eq!(texels[(height - 1) * width + x], 0);
    }
    for y in 0..height {
        assert_eq!(texels[y * width], 0);
        assert_eq!(texels[y * width + (width - 1)], 0);
    }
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
    let (params, _caster) =
        ShadowParameters::lowered(&far_shadow, AffineTransform::IDENTITY, BlendMode::SrcOver)?;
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
        let (params, _caster) =
            ShadowParameters::lowered(&shadow, AffineTransform::IDENTITY, BlendMode::SrcOver)?;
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

#[test]
fn translated_scaled_paths_share_mask_keys_across_integer_and_subpixel_scroll_offsets()
-> Result<(), DrawError> {
    use super::AtlasMaskKey;
    use crate::geometry::VectorPoint;
    use crate::paint::Paint;
    use crate::path::{PathCommand, PathContour, PathData};
    use crate::primitive::{LoweringScope, PathCache, PrimitiveOp, PrimitiveShape};
    use crate::scene::PrimitiveCommand;
    use crate::shape::ShapeArena;

    let p = |x: f64, y: f64| VectorPoint::new(x, y);
    let icon = Arc::new(PathData::from_contours(vec![PathContour::new(vec![
        PathCommand::MoveTo(p(3.0, 6.0)?),
        PathCommand::LineTo(p(21.0, 12.0)?),
        PathCommand::LineTo(p(6.0, 21.0)?),
        PathCommand::Close,
    ])]));
    let command = PrimitiveCommand::FillPath {
        path: Arc::clone(&icon),
        rule: FillRule::NonZero,
        paint: Paint::solid(WorkingColor::from_srgb_u8(240, 240, 240, 255)),
    };
    let mut shapes = ShapeArena::default();
    let mut cache = PathCache::default();
    let scale = 2.0 * (16.0 / 24.0);

    let mut lower_at = |dx: f64, dy: f64| -> Result<(AtlasMaskKey, [i32; 2], bool), DrawError> {
        let transform =
            AffineTransform::translation(dx, dy)?.concat(AffineTransform::scale(scale, scale)?)?;
        let scope = LoweringScope {
            transform,
            ..LoweringScope::ROOT
        };
        let op = PrimitiveOp::lower(&command, scope, &mut shapes, &mut cache)?
            .ok_or(DrawError::GeometryOverflow)?;
        let PrimitiveShape::Path(path) = op.shape() else {
            return Err(DrawError::GeometryOverflow);
        };
        let spec = PathMaskSpec::of(path, 256).ok_or(DrawError::GeometryOverflow)?;
        Ok((
            spec.key(),
            spec.origin(),
            matches!(spec.mode(), PathMaskMode::Direct),
        ))
    };

    let (first_key, first_origin, first_direct) = lower_at(100.0, 200.0)?;
    let (second_key, second_origin, second_direct) = lower_at(100.0, 540.0)?;
    assert!(first_direct);
    assert!(second_direct);
    assert_eq!(first_key, second_key);
    assert_eq!(hash_of(&first_key), hash_of(&second_key));
    assert_ne!(first_origin, second_origin);

    let (subpixel_one_key, subpixel_one_origin, subpixel_one_direct) = lower_at(100.13, 200.27)?;
    let (subpixel_two_key, subpixel_two_origin, subpixel_two_direct) = lower_at(100.67, 204.91)?;
    assert!(!subpixel_one_direct);
    assert!(!subpixel_two_direct);
    assert_eq!(subpixel_one_key, subpixel_two_key);
    assert_eq!(hash_of(&subpixel_one_key), hash_of(&subpixel_two_key));
    assert_eq!(subpixel_one_origin, subpixel_two_origin);

    for [sx, sy] in [[-1.0, 1.0], [1.0, -1.0], [-1.0, -1.0]] {
        let mut lower_reflected =
            |dx: f64, dy: f64| -> Result<(AtlasMaskKey, [i32; 2], bool), DrawError> {
                let transform = AffineTransform::translation(dx, dy)?
                    .concat(AffineTransform::scale(sx, sy)?)?;
                let scope = LoweringScope {
                    transform,
                    ..LoweringScope::ROOT
                };
                let op = PrimitiveOp::lower(&command, scope, &mut shapes, &mut cache)?
                    .ok_or(DrawError::GeometryOverflow)?;
                let PrimitiveShape::Path(path) = op.shape() else {
                    return Err(DrawError::GeometryOverflow);
                };
                let spec = PathMaskSpec::of(path, 256).ok_or(DrawError::GeometryOverflow)?;
                Ok((
                    spec.key(),
                    spec.origin(),
                    matches!(spec.mode(), PathMaskMode::Direct),
                ))
            };
        let (zero_key, zero_origin, zero_direct) = lower_reflected(0.0, 0.0)?;
        let (shifted_key, shifted_origin, shifted_direct) = lower_reflected(80.0, 40.0)?;
        assert!(zero_direct);
        assert!(shifted_direct);
        assert_eq!(zero_key, shifted_key);
        assert_eq!(hash_of(&zero_key), hash_of(&shifted_key));
        assert_ne!(zero_origin, shifted_origin);
    }
    Ok(())
}
