// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::color::WorkingColor;
use crate::geometry::VectorPoint;
use crate::path::{FLATTENING_TOLERANCE_PX, PathCommand, PathContour};
use crate::scalar::PositiveScalar;
use crate::stroke::{StrokeCap, StrokeJoin};
use std::collections::HashSet;
use std::f64::consts::PI;

fn transformed_segment_bounds(
    segments: &[FlatSegment],
    to_device: AffineTransform,
) -> Result<Option<PixelRect>, DrawError> {
    let transformed: Arc<[FlatSegment]> = transform_segments(segments, to_device)?.into();
    Ok(PathShape::of_segments(transformed, FillRule::NonZero)?.map(|shape| shape.bounds()))
}

fn curved_icon() -> Result<Arc<PathData>, DrawError> {
    let p = |x: f64, y: f64| VectorPoint::new(x, y);
    Ok(Arc::new(PathData::from_contours(vec![PathContour::new(
        vec![
            PathCommand::MoveTo(p(4.0, 12.0)?),
            PathCommand::CubicTo(p(4.0, 5.0)?, p(20.0, 5.0)?, p(20.0, 12.0)?),
            PathCommand::QuadTo(p(20.0, 20.0)?, p(12.0, 20.0)?),
            PathCommand::LineTo(p(4.0, 12.0)?),
        ],
    )])))
}

fn round_stroke(width: f64) -> Result<Stroke, DrawError> {
    Ok(Stroke {
        width: PositiveScalar::new(width)?,
        join: StrokeJoin::Round,
        cap: StrokeCap::Round,
    })
}

#[test]
fn rotating_and_subpixel_scrolling_a_stroked_path_reuses_one_local_cache_entry()
-> Result<(), DrawError> {
    let icon = curved_icon()?;
    let stroke = round_stroke(2.0)?;
    let mut cache = PathCache::default();
    let dpr = 2.625;
    let scale = AffineTransform::scale(dpr, dpr)?;

    for step in 0..24 {
        let angle = f64::from(step) * (2.0 * PI / 24.0);
        let shift = AffineTransform::translation(
            10.0 + f64::from(step) * 0.13,
            20.0 + f64::from(step) * 0.27,
        )?;
        let transform = shift
            .concat(AffineTransform::rotation(angle)?)?
            .concat(scale)?;
        let segments = cache.cached(&icon, Some(stroke), transform)?;
        assert!(!segments.is_empty());
        assert_eq!(cache.local.len(), 1);
        cache.forget_unused();
    }

    assert_eq!(cache.local.len(), 1);
    assert_eq!(cache.entries.len(), 1);
    cache.forget_unused();
    assert!(cache.local.is_empty());
    assert!(cache.entries.is_empty());
    assert_eq!(Arc::strong_count(&icon), 1);
    Ok(())
}

#[test]
fn subpixel_scrolling_a_non_uniformly_scaled_path_reuses_one_local_cache_entry()
-> Result<(), DrawError> {
    let icon = curved_icon()?;
    let stroke = round_stroke(1.5)?;
    let mut cache = PathCache::default();
    let stretch = AffineTransform::scale(2.0, 3.5)?;

    for step in 0..8 {
        let shift = AffineTransform::translation(f64::from(step) * 0.17, f64::from(step) * 0.31)?;
        let transform = shift.concat(stretch)?;
        let segments = cache.cached(&icon, Some(stroke), transform)?;
        assert!(!segments.is_empty());
        assert_eq!(cache.local.len(), 1);
        cache.forget_unused();
    }
    Ok(())
}

#[test]
fn cached_rotated_segments_stay_within_flattening_tolerance_of_direct_flattening()
-> Result<(), DrawError> {
    let icon = curved_icon()?;
    let mut cache = PathCache::default();
    let transform = AffineTransform::translation(13.4, 7.8)?
        .concat(AffineTransform::rotation(0.73)?)?
        .concat(AffineTransform::scale(2.625, 2.625)?)?;
    let cached = cache.segments(&icon, transform)?;
    let direct = flatten_path(&icon, transform)?;
    let max_deviation = cached
        .iter()
        .flat_map(|segment| [segment.start(), segment.end()])
        .map(|point| {
            direct
                .iter()
                .map(|edge| {
                    let near = edge.nearest_to(point);
                    libm::hypot(point[0] - near[0], point[1] - near[1])
                })
                .fold(f64::INFINITY, f64::min)
        })
        .fold(0.0, f64::max);
    assert!(
        max_deviation <= FLATTENING_TOLERANCE_PX,
        "max deviation {max_deviation} exceeded {FLATTENING_TOLERANCE_PX}"
    );
    Ok(())
}

#[test]
fn same_without_placement_ignores_leaf_offset_changes_and_detects_local_changes()
-> Result<(), DrawError> {
    let rect = RoundedRect::sharp(PixelRect::from_origin_size(0.0, 0.0, 20.0, 10.0)?);
    let red = Paint::solid(WorkingColor::from_srgb_u8(220, 40, 40, 255));
    let blue = Paint::solid(WorkingColor::from_srgb_u8(40, 40, 220, 255));
    let command = PrimitiveCommand::FillRoundedRect {
        shape: rect,
        paint: red,
    };
    let other_command = PrimitiveCommand::FillRoundedRect {
        shape: rect,
        paint: blue,
    };
    let first_scope = LoweringScope {
        transform: AffineTransform::translation(10.25, 20.5)?,
        ..LoweringScope::ROOT
    }
    .entering_leaf()?;
    let scrolled_scope = LoweringScope {
        transform: AffineTransform::translation(10.25, 84.5)?,
        ..LoweringScope::ROOT
    }
    .entering_leaf()?;

    let mut first_shapes = ShapeArena::default();
    let mut scrolled_shapes = ShapeArena::default();
    let mut paths = PathCache::default();
    let first = PrimitiveOp::lower(&command, first_scope, &mut first_shapes, &mut paths)?;
    let scrolled = PrimitiveOp::lower(&command, scrolled_scope, &mut scrolled_shapes, &mut paths)?;
    let recolored = PrimitiveOp::lower(
        &other_command,
        scrolled_scope,
        &mut scrolled_shapes,
        &mut paths,
    )?;

    let (Some(first), Some(scrolled), Some(recolored)) = (first, scrolled, recolored) else {
        return Err(DrawError::GeometryOverflow);
    };
    assert_ne!(first, scrolled);
    assert!(first.same_without_placement_in(&first_shapes, &scrolled, &scrolled_shapes));
    assert!(!first.same_without_placement_in(&first_shapes, &recolored, &scrolled_shapes));
    Ok(())
}

#[test]
fn same_without_placement_in_matches_across_shifted_shape_and_clip_indices() -> Result<(), DrawError>
{
    let rect = RoundedRect::new(
        PixelRect::from_origin_size(0.0, 0.0, 20.0, 10.0)?,
        crate::geometry::CornerRadii::uniform(4.0)?,
    );
    let clip_rect = RoundedRect::new(
        PixelRect::from_origin_size(0.0, 0.0, 18.0, 8.0)?,
        crate::geometry::CornerRadii::uniform(3.0)?,
    );
    let red = Paint::solid(WorkingColor::from_srgb_u8(220, 40, 40, 255));
    let command = PrimitiveCommand::FillRoundedRect {
        shape: rect,
        paint: red,
    };
    let mut paths = PathCache::default();

    let mut first_shapes = ShapeArena::default();
    let filler = RoundedRectShape::new(rect, AffineTransform::IDENTITY)?;
    let filler_id = first_shapes.push(filler);
    let first_clip = first_shapes.clip_within(
        None,
        RoundedRectShape::new(clip_rect, AffineTransform::IDENTITY)?,
    );
    let first_scope = LoweringScope {
        transform: AffineTransform::translation(10.0, 20.0)?,
        ..LoweringScope::ROOT
    }
    .entering_leaf()?;
    let first_scope = LoweringScope {
        clip: first_clip,
        ..first_scope
    };
    let first = PrimitiveOp::lower(&command, first_scope, &mut first_shapes, &mut paths)?
        .ok_or(DrawError::GeometryOverflow)?;

    let mut second_shapes = ShapeArena::default();
    let second_clip = second_shapes.clip_within(
        None,
        RoundedRectShape::new(clip_rect, AffineTransform::IDENTITY)?,
    );
    let second_scope = LoweringScope {
        transform: AffineTransform::translation(10.0, 84.0)?,
        ..LoweringScope::ROOT
    }
    .entering_leaf()?;
    let second_scope = LoweringScope {
        clip: second_clip,
        ..second_scope
    };
    let second = PrimitiveOp::lower(&command, second_scope, &mut second_shapes, &mut paths)?
        .ok_or(DrawError::GeometryOverflow)?;

    assert_ne!(filler_id, first_shapes.push(filler));
    assert_ne!(first.shape(), second.shape());
    assert_ne!(first.clip(), second.clip());
    assert!(first.same_without_placement_in(&first_shapes, &second, &second_shapes));
    Ok(())
}

#[test]
fn rebasing_a_field_op_shifts_exact_member_ring_shape_ids() -> Result<(), DrawError> {
    let rect = RoundedRect::new(
        PixelRect::from_origin_size(0.0, 0.0, 20.0, 12.0)?,
        crate::geometry::CornerRadii::uniform(4.0)?,
    );
    let field = Arc::new(crate::field::UnionField::new(
        crate::field::FieldMember::Rounded(crate::field::RoundedBox::of(&rect)?),
        Vec::new(),
        crate::scalar::NonNegativeScalar::new(2.0)?,
    )?);
    let command = PrimitiveCommand::FillField {
        field,
        area: crate::field::FieldArea::INSIDE,
        paint: Paint::solid(WorkingColor::from_srgb_u8(200, 120, 40, 255)),
    };
    let mut paths = PathCache::default();
    let (local_arena, op) = crate::shape::LocalShapeArena::build(|shapes| {
        PrimitiveOp::lower(&command, LoweringScope::ROOT, shapes, &mut paths)?
            .ok_or(DrawError::GeometryOverflow)
    })?;

    let mut target_arena = ShapeArena::default();
    let filler = RoundedRectShape::new(rect, AffineTransform::IDENTITY)?;
    let first_filler = target_arena.push(filler);
    let second_filler = target_arena.push(filler);
    assert_ne!(first_filler, second_filler);
    let (shape_base, outline_base) = target_arena.append(&local_arena);
    let rebased = op.rebased(shape_base, outline_base, Placement::ROOT);

    let PrimitiveShape::Field(shifted_field) = rebased.shape() else {
        return Err(DrawError::GeometryOverflow);
    };
    let Some(crate::shape::ExactMemberArea::Rings(rings)) = shifted_field.members()[0].exact()
    else {
        return Err(DrawError::GeometryOverflow);
    };
    assert_ne!(rings.as_slice(), []);
    let mut direct_arena = ShapeArena::default();
    let direct = PrimitiveOp::lower(&command, LoweringScope::ROOT, &mut direct_arena, &mut paths)?
        .ok_or(DrawError::GeometryOverflow)?;
    assert_ne!(rebased.shape(), direct.shape());
    assert!(rebased.same_without_placement_in(&target_arena, &direct, &direct_arena));
    Ok(())
}

#[test]
fn canonical_scale_preserves_on_grid_scales_absorbs_ulp_noise_and_rounds_off_grid_scales_upward()
-> Result<(), DrawError> {
    for scale in [0.625, 0.75, 1.0, 1.5, 2.0, 2.625, 3.5] {
        assert_eq!(canonical_scale(scale).to_bits(), scale.to_bits());
        assert_eq!(canonical_scale(scale.next_up()).to_bits(), scale.to_bits());
        assert_eq!(
            canonical_scale(scale.next_down()).to_bits(),
            scale.to_bits()
        );
    }
    for (base, off_grid) in [
        (1.0, 4.0 / 3.0),
        (1.0, 1.0 + 1.0e-9),
        (0.625, 0.625 + 1.0e-9),
    ] {
        let rounded = canonical_scale(off_grid);
        assert!(rounded >= off_grid);
        assert!(rounded > base);
    }
    let decomposed = decompose_path_transform(AffineTransform::IDENTITY)?;
    assert_eq!(decomposed.local_transform, AffineTransform::IDENTITY);
    assert_eq!(decomposed.to_device, AffineTransform::IDENTITY);
    Ok(())
}

#[test]
fn rotating_path_across_3600_angles_at_icon_scales_keeps_one_local_cache_entry()
-> Result<(), DrawError> {
    let icon = curved_icon()?;
    let stroke = round_stroke(2.0)?;
    for scale in [0.625, 0.75, 1.0, 1.5, 3.5] {
        let mut cache = PathCache::default();
        let mut keys = HashSet::new();
        let mut first_segments = None;
        let scale_transform = AffineTransform::scale(scale, scale)?;
        for step in 0..3600 {
            let angle = f64::from(step) * (2.0 * PI / 3600.0);
            let transform = AffineTransform::translation(24.25, 36.75)?
                .concat(AffineTransform::rotation(angle)?)?
                .concat(scale_transform)?;
            let decomposed = decompose_path_transform(transform)?;
            keys.extend([decomposed.local_key]);
            let lowered = cache
                .lowered(&icon, Some(stroke), transform)?
                .ok_or(DrawError::GeometryOverflow)?;
            let LoweredPath::Canonical {
                canonical, bounds, ..
            } = lowered
            else {
                return Err(DrawError::GeometryOverflow);
            };
            if let Some(previous) = &first_segments {
                assert!(Arc::ptr_eq(previous, canonical.shared_segments()));
            } else {
                first_segments = Some(Arc::clone(canonical.shared_segments()));
            }
            if step % 10 == 0 {
                let exact =
                    transformed_segment_bounds(canonical.shared_segments(), canonical.to_device())?;
                assert_eq!(Some(bounds), exact);
            }
            assert_eq!(cache.local.len(), 1);
            cache.forget_unused();
        }
        assert_eq!(keys.len(), 1);
    }
    Ok(())
}

#[test]
fn a_static_frame_keeps_the_local_cache_entry_alive_for_subsequent_scrolling_or_rotation()
-> Result<(), DrawError> {
    let icon = curved_icon()?;
    let stroke = round_stroke(2.0)?;
    let mut cache = PathCache::default();
    let initial = AffineTransform::translation(10.25, 20.5)?;

    let first = cache.cached(&icon, Some(stroke), initial)?;
    let initial_local = cache
        .local
        .values()
        .next()
        .and_then(|cached| cached.geometry.as_ref())
        .map(|geometry| Arc::clone(geometry.shared_segments()))
        .ok_or(DrawError::GeometryOverflow)?;
    cache.forget_unused();

    let second = cache.cached(&icon, Some(stroke), initial)?;
    assert!(Arc::ptr_eq(&first, &second));
    cache.forget_unused();
    assert_eq!(cache.local.len(), 1);

    let scrolled = AffineTransform::translation(10.75, 24.25)?;
    let third = cache.cached(&icon, Some(stroke), scrolled)?;
    assert!(!third.is_empty());
    assert_eq!(cache.local.len(), 1);
    let reused_local = cache
        .local
        .values()
        .next()
        .and_then(|cached| cached.geometry.as_ref())
        .map(|geometry| Arc::clone(geometry.shared_segments()))
        .ok_or(DrawError::GeometryOverflow)?;
    assert!(Arc::ptr_eq(&initial_local, &reused_local));
    Ok(())
}

#[test]
fn lowered_rotating_similarity_path_reuses_canonical_local_cache_and_static_materialization()
-> Result<(), DrawError> {
    let icon = curved_icon()?;
    let stroke = round_stroke(2.0)?;
    let mut cache = PathCache::default();
    let mut shapes = ShapeArena::default();
    let paint = Paint::solid(WorkingColor::from_srgb_u8(240, 240, 240, 255));
    let scale = AffineTransform::scale(2.0, 2.0)?;
    let mut first_canonical = None;

    for angle in [0.37, 1.2, 2.5] {
        let transform = AffineTransform::translation(32.0, 28.0)?
            .concat(AffineTransform::rotation(angle)?)?
            .concat(scale)?;
        let op = PrimitiveOp::lower(
            &PrimitiveCommand::StrokePath {
                path: Arc::clone(&icon),
                stroke,
                paint: paint.clone(),
            },
            LoweringScope {
                transform,
                ..LoweringScope::ROOT
            },
            &mut shapes,
            &mut cache,
        )?
        .ok_or(DrawError::GeometryOverflow)?;
        let PrimitiveShape::Path(path) = op.shape() else {
            return Err(DrawError::GeometryOverflow);
        };
        let canonical = path.canonical_path().ok_or(DrawError::GeometryOverflow)?;
        if let Some(previous) = &first_canonical {
            assert!(Arc::ptr_eq(previous, canonical.shared_segments()));
        } else {
            first_canonical = Some(Arc::clone(canonical.shared_segments()));
        }
        assert_eq!(cache.local.len(), 1);
        cache.forget_unused();
        assert_eq!(cache.entries.len(), 1);
    }

    let static_transform = AffineTransform::translation(32.0, 28.0)?
        .concat(AffineTransform::rotation(0.9)?)?
        .concat(scale)?;
    let lower_static =
        |cache: &mut PathCache, shapes: &mut ShapeArena| -> Result<PathShape, DrawError> {
            let op = PrimitiveOp::lower(
                &PrimitiveCommand::StrokePath {
                    path: Arc::clone(&icon),
                    stroke,
                    paint: paint.clone(),
                },
                LoweringScope {
                    transform: static_transform,
                    ..LoweringScope::ROOT
                },
                shapes,
                cache,
            )?
            .ok_or(DrawError::GeometryOverflow)?;
            let PrimitiveShape::Path(path) = op.shape() else {
                return Err(DrawError::GeometryOverflow);
            };
            Ok(path.clone())
        };
    let first_static = lower_static(&mut cache, &mut shapes)?;
    let first_materialized = Arc::clone(first_static.shared_segments());
    cache.forget_unused();
    let second_static = lower_static(&mut cache, &mut shapes)?;
    assert_eq!(first_static, second_static);
    assert!(Arc::ptr_eq(
        &first_materialized,
        second_static.shared_segments()
    ));

    let mut fresh_cache = PathCache::default();
    let direct = fresh_cache.cached(&icon, Some(stroke), static_transform)?;
    assert_eq!(first_static.segments(), direct.as_ref());
    let exact_shape =
        PathShape::of_segments(direct, FillRule::NonZero)?.ok_or(DrawError::GeometryOverflow)?;
    assert_ne!(first_static, exact_shape);

    cache.forget_unused();
    cache.forget_unused();
    assert!(cache.local.is_empty());
    assert!(cache.entries.is_empty());
    drop(first_canonical);
    drop(first_materialized);
    drop(first_static);
    drop(second_static);
    drop(fresh_cache);
    assert_eq!(Arc::strong_count(&icon), 1);
    Ok(())
}

#[test]
fn lowered_translated_path_reuses_local_segments_and_computes_exact_bounds() -> Result<(), DrawError>
{
    let icon = curved_icon()?;
    let stroke = round_stroke(2.0)?;
    let mut cache = PathCache::default();
    let mut shapes = ShapeArena::default();
    let paint = Paint::solid(WorkingColor::from_srgb_u8(240, 240, 240, 255));
    let scale = AffineTransform::scale(2.0, 2.0)?;
    let mut first_segments = None;

    for (tx, ty) in [(10.0, 20.0), (45.25, 81.5), (128.0, 256.0)] {
        let transform = AffineTransform::translation(tx, ty)?.concat(scale)?;
        let op = PrimitiveOp::lower(
            &PrimitiveCommand::StrokePath {
                path: Arc::clone(&icon),
                stroke,
                paint: paint.clone(),
            },
            LoweringScope {
                transform,
                ..LoweringScope::ROOT
            },
            &mut shapes,
            &mut cache,
        )?
        .ok_or(DrawError::GeometryOverflow)?;
        let PrimitiveShape::Path(path) = op.shape() else {
            return Err(DrawError::GeometryOverflow);
        };
        let canonical = path.canonical_path().ok_or(DrawError::GeometryOverflow)?;
        if let Some(previous) = &first_segments {
            assert!(Arc::ptr_eq(previous, canonical.shared_segments()));
        } else {
            first_segments = Some(Arc::clone(canonical.shared_segments()));
        }
        let expected_bounds =
            transformed_segment_bounds(canonical.shared_segments(), canonical.to_device())?;
        assert_eq!(Some(path.bounds()), expected_bounds);
        assert_eq!(cache.local.len(), 1);
    }
    Ok(())
}
