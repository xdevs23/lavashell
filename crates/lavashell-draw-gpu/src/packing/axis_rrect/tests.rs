// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::instance_space::LeafKey;
use crate::packing::geometry::{covered_hole, rect_area};
use crate::packing::leaves::PackedLeaf;
use crate::packing::test_support::{
    NoExternalImages, SurfacePacker, assert_pairwise_disjoint, pack_specialized, quad_rect,
};
use lavashell_draw::{
    AffineTransform, CornerRadii, CornerRadius, DrawError, FramePlanner, FrameSession,
    GradientExtend, GradientKind, GradientSpec, GradientStop, GradientStops, InterpolationSpace,
    OutputHeadroom, Paint, PixelExtent, PixelRect, PositiveScalar, RetainedLeaf, RoundedRect,
    RoundedRectShape, RoundedShadow, ShadowInterior, UnitInterval, VectorPoint, WorkingColor,
};
use lavashell_draw_shaders::MenuGroup;
use lavashell_draw_shaders::records::AxisRrectRecord;
use lavashell_draw_shaders::shader_codes::{ShaderCode, ShapeKind};
use lavashell_test_draw_gpu::StandInSampling;
use std::sync::Arc;

fn solid() -> Paint {
    Paint::solid(WorkingColor::from_srgb_u8(210, 90, 120, 255))
}

fn gradient() -> Result<Paint, DrawError> {
    let stops = GradientStops::new(
        GradientStop::new(
            UnitInterval::ZERO,
            WorkingColor::from_srgb_u8(240, 90, 40, 255),
        ),
        vec![GradientStop::new(
            UnitInterval::ONE,
            WorkingColor::from_srgb_u8(40, 120, 240, 255),
        )],
    )?;
    Ok(Paint::gradient(Arc::new(GradientSpec::new(
        GradientKind::Linear {
            start: VectorPoint::new(0.0, 0.0)?,
            end: VectorPoint::new(512.0, 512.0)?,
        },
        stops,
        GradientExtend::Clamp,
        InterpolationSpace::Oklab,
    )?)))
}

fn make_shape(
    edges: [f64; 4],
    radii: CornerRadii,
    transform: AffineTransform,
) -> Result<RoundedRectShape, DrawError> {
    let [min_x, min_y, max_x, max_y] = edges;
    RoundedRectShape::new(
        RoundedRect::new(PixelRect::from_edges(min_x, min_y, max_x, max_y)?, radii),
        transform,
    )
}

#[test]
fn axis_geometry_rejects_rotated_and_sheared_transforms() -> Result<(), DrawError> {
    let radii = CornerRadii::uniform(8.0)?;
    let rotated = make_shape(
        [0.0, 0.0, 40.0, 30.0],
        radii,
        AffineTransform::rotation(0.25)?,
    )?;
    assert!(AxisRrectGeometry::of(&rotated).is_none());
    let sheared = make_shape(
        [0.0, 0.0, 40.0, 30.0],
        radii,
        AffineTransform::new([1.0, 0.0, 0.2, 1.0, 0.0, 0.0])?,
    )?;
    assert!(AxisRrectGeometry::of(&sheared).is_none());
    Ok(())
}

#[test]
fn axis_geometry_flips_corners_under_negative_scales() -> Result<(), DrawError> {
    let radii = CornerRadii::new(
        CornerRadius::elliptical(2.0, 3.0)?,
        CornerRadius::elliptical(4.0, 5.0)?,
        CornerRadius::elliptical(6.0, 7.0)?,
        CornerRadius::elliptical(8.0, 9.0)?,
    );
    let flipped_x = make_shape(
        [10.0, 20.0, 110.0, 80.0],
        radii,
        AffineTransform::new([-2.0, 0.0, 0.0, 3.0, 300.0, 10.0])?,
    )?;
    let geometry_x = AxisRrectGeometry::of(&flipped_x);
    assert!(geometry_x.is_some());
    if let Some(geometry) = geometry_x {
        assert_eq!(geometry.bounds, [80.0, 70.0, 280.0, 250.0]);
        assert_eq!(
            geometry.corners,
            [[8.0, 15.0], [4.0, 9.0], [16.0, 27.0], [12.0, 21.0]]
        );
    }

    let flipped_both = make_shape(
        [10.0, 20.0, 110.0, 80.0],
        radii,
        AffineTransform::new([-1.0, 0.0, 0.0, -1.0, 200.0, 200.0])?,
    )?;
    let geometry_both = AxisRrectGeometry::of(&flipped_both);
    assert!(geometry_both.is_some());
    if let Some(geometry) = geometry_both {
        assert_eq!(geometry.bounds, [90.0, 120.0, 190.0, 180.0]);
        assert_eq!(
            geometry.corners,
            [[6.0, 7.0], [8.0, 9.0], [2.0, 3.0], [4.0, 5.0]]
        );
    }
    Ok(())
}

#[test]
fn axis_geometry_f32_record_enforces_disjoint_corner_boxes_and_flushes_subnormals()
-> Result<(), DrawError> {
    let base = 1_000_000.0;
    let width = 3.0_f64.next_up();
    let shape = make_shape(
        [base, base, base + width, base + width],
        CornerRadii::uniform(width / 2.0)?,
        AffineTransform::IDENTITY,
    )?;
    let geometry = AxisRrectGeometry::of(&shape);
    assert!(geometry.is_some());
    if let Some(geometry) = geometry {
        let record = geometry.record()?;
        assert!(record.is_some());
        if let Some((
            AxisRrectRecord {
                bounds,
                top_radii,
                bottom_radii,
            },
            is_sharp,
        )) = record
        {
            assert!(!is_sharp);
            let w = bounds[2] - bounds[0];
            let h = bounds[3] - bounds[1];
            assert!(top_radii[0] + top_radii[2] <= w);
            assert!(bottom_radii[2] + bottom_radii[0] <= w);
            assert!(top_radii[1] + bottom_radii[3] <= h);
            assert!(top_radii[3] + bottom_radii[1] <= h);
        }
    }

    let subnormal = make_shape(
        [0.0, 0.0, 40.0, 40.0],
        CornerRadii::uniform(1e-40)?,
        AffineTransform::IDENTITY,
    )?;
    let subnormal_geometry = AxisRrectGeometry::of(&subnormal);
    assert!(subnormal_geometry.is_some());
    if let Some(geometry) = subnormal_geometry {
        let record = geometry.record()?;
        assert_eq!(
            record,
            Some((
                AxisRrectRecord {
                    bounds: [0.0, 0.0, 40.0, 40.0],
                    top_radii: [0.0; 4],
                    bottom_radii: [0.0; 4],
                },
                true,
            ))
        );
    }
    Ok(())
}

#[test]
fn axis_geometry_contains_accepts_concentric_and_rejects_protruding_corners()
-> Result<(), DrawError> {
    let outer = make_shape(
        [10.0, 10.0, 110.0, 90.0],
        CornerRadii::uniform(16.0)?,
        AffineTransform::IDENTITY,
    )?;
    let concentric = make_shape(
        [14.0, 14.0, 106.0, 86.0],
        CornerRadii::uniform(12.0)?,
        AffineTransform::IDENTITY,
    )?;
    let deep_sharp = make_shape(
        [26.0, 26.0, 94.0, 74.0],
        CornerRadii::uniform(0.0)?,
        AffineTransform::IDENTITY,
    )?;
    let protruding_sharp = make_shape(
        [12.0, 12.0, 108.0, 88.0],
        CornerRadii::uniform(0.0)?,
        AffineTransform::IDENTITY,
    )?;
    let outer_geometry = AxisRrectGeometry::of(&outer);
    let concentric_geometry = AxisRrectGeometry::of(&concentric);
    let deep_sharp_geometry = AxisRrectGeometry::of(&deep_sharp);
    let protruding_geometry = AxisRrectGeometry::of(&protruding_sharp);
    assert!(
        outer_geometry
            .zip(concentric_geometry)
            .is_some_and(|(o, i)| o.contains(&i))
    );
    assert!(
        outer_geometry
            .zip(deep_sharp_geometry)
            .is_some_and(|(o, i)| o.contains(&i))
    );
    assert!(
        outer_geometry
            .zip(protruding_geometry)
            .is_some_and(|(o, i)| !o.contains(&i))
    );
    Ok(())
}

#[test]
fn band_rechecks_containment_after_f32_narrowing() -> Result<(), GpuDrawError> {
    let inset = 3.0e-6;
    let outer = RoundedRect::new(
        PixelRect::from_edges(100.0, 100.0, 200.0, 200.0)?,
        CornerRadii::uniform(16.0)?,
    );
    let inner = RoundedRect::new(
        PixelRect::from_edges(100.0 + inset, 100.0 + inset, 200.0 - inset, 200.0 - inset)?,
        CornerRadii::uniform(16.0 - inset)?,
    );
    let outer_shape = RoundedRectShape::new(outer, AffineTransform::IDENTITY)?;
    let inner_shape = RoundedRectShape::new(inner, AffineTransform::IDENTITY)?;
    let (Some(outer_geometry), Some(inner_geometry)) = (
        AxisRrectGeometry::of(&outer_shape),
        AxisRrectGeometry::of(&inner_shape),
    ) else {
        return Err(GpuDrawError::Draw(DrawError::TransformOverflow));
    };
    assert!(outer_geometry.contains(&inner_geometry));
    let (Some((outer_record, outer_sharp)), Some((inner_record, inner_sharp))) =
        (outer_geometry.record()?, inner_geometry.record()?)
    else {
        return Err(GpuDrawError::Draw(DrawError::TransformOverflow));
    };
    assert!(!outer_sharp && !inner_sharp);
    assert!(
        !AxisRrectGeometry::from_record(outer_record)
            .contains(&AxisRrectGeometry::from_record(inner_record))
    );
    let packed = pack_specialized(256, |leaf| {
        leaf.fill_band(outer, inner, solid());
        Ok(())
    })?;
    assert_eq!(packed.groups(), [MenuGroup::Clipped.group()]);
    assert!(
        packed.runs[0]
            .1
            .iter()
            .all(|instance| instance.shape[0] == ShapeKind::Band.code())
    );
    Ok(())
}

#[test]
fn unclipped_axis_rounded_rects_route_directly_to_rects_and_rect_gradients_without_splitting()
-> Result<(), GpuDrawError> {
    let card_rect = PixelRect::from_edges(20.0, 20.0, 220.0, 140.0)?;
    let card = RoundedRect::new(card_rect, CornerRadii::uniform(16.0)?);
    let orb_rect = PixelRect::from_edges(260.0, 20.0, 420.0, 180.0)?;
    let orb = RoundedRect::new(orb_rect, CornerRadii::uniform(80.0)?);
    let clip_rect = RoundedRect::sharp(PixelRect::from_edges(0.0, 0.0, 500.0, 500.0)?);
    let grad = gradient()?;
    let packed = pack_specialized(512, |leaf| {
        leaf.clipped(clip_rect, |inside| {
            inside.fill_rounded_rect(card, solid());
            inside.fill_rounded_rect(orb, grad);
        });
        Ok(())
    })?;
    assert_eq!(
        packed.groups(),
        [MenuGroup::Rects.group(), MenuGroup::RectGradients.group()]
    );
    assert_eq!(packed.runs[0].1.len(), 1);
    assert_eq!(
        packed.runs[0].1[0].shape[0],
        ShapeKind::AxisRoundedRect.code()
    );
    assert_eq!(quad_rect(packed.runs[0].1[0].quad)?, card_rect);
    assert_eq!(packed.runs[1].1.len(), 1);
    assert_eq!(
        packed.runs[1].1[0].shape[0],
        ShapeKind::AxisRoundedRect.code()
    );
    assert_eq!(quad_rect(packed.runs[1].1[0].quad)?, orb_rect);
    Ok(())
}

#[test]
fn concentric_axis_band_routes_to_rects_with_carved_interior_and_protruding_band_falls_back()
-> Result<(), GpuDrawError> {
    let outer = RoundedRect::new(
        PixelRect::from_edges(40.0, 40.0, 240.0, 180.0)?,
        CornerRadii::uniform(20.0)?,
    );
    let inner = RoundedRect::new(
        PixelRect::from_edges(46.0, 46.0, 234.0, 174.0)?,
        CornerRadii::uniform(14.0)?,
    );
    let packed = pack_specialized(512, |leaf| {
        leaf.fill_band(outer, inner, solid());
        Ok(())
    })?;
    assert_eq!(packed.groups(), [MenuGroup::Rects.group()]);
    assert_eq!(packed.runs[0].1.len(), 4);
    let expected_hole = covered_hole(&RoundedRectShape::new(inner, AffineTransform::IDENTITY)?);
    let mut quads = Vec::new();
    for instance in &packed.runs[0].1 {
        assert_eq!(instance.shape[0], ShapeKind::AxisBand.code());
        let rect = quad_rect(instance.quad)?;
        assert!(expected_hole.is_some_and(|hole| !rect.overlaps(hole)));
        quads.push(rect);
    }
    assert_pairwise_disjoint(&quads);
    let covered_area: f64 = quads.iter().copied().map(rect_area).sum();
    assert_eq!(
        covered_area,
        rect_area(outer.rect) - expected_hole.map_or(0.0, rect_area)
    );

    let protruding_inner = RoundedRect::sharp(PixelRect::from_edges(42.0, 42.0, 238.0, 178.0)?);
    let fallback = pack_specialized(512, |leaf| {
        leaf.fill_band(outer, protruding_inner, solid());
        Ok(())
    })?;
    assert_eq!(fallback.groups(), [MenuGroup::Clipped.group()]);
    assert!(
        fallback.runs[0]
            .1
            .iter()
            .all(|instance| instance.shape[0] == ShapeKind::Band.code())
    );
    Ok(())
}

fn pack_retained_leaf(
    packer: &mut SurfacePacker,
    leaf: &RetainedLeaf,
    offset: [f64; 2],
    outer_clip: Option<RoundedRect>,
) -> Result<Option<Arc<PackedLeaf<StandInSampling>>>, GpuDrawError> {
    let mut session = FrameSession::default();
    let mut draft = session.begin(PixelExtent::new(256, 256)?);
    let shift = AffineTransform::translation(offset[0], offset[1])?;
    let filler = RoundedRect::sharp(PixelRect::from_edges(0.0, 0.0, 2.0, 2.0)?);
    let pushes_clip_shape = outer_clip.is_some_and(|clip| {
        clip.radii
            .corners()
            .into_iter()
            .any(|radius| radius.x().get() > 0.0 && radius.y().get() > 0.0)
    });
    draft.draw(|frame| {
        if !pushes_clip_shape {
            frame.fill_rounded_rect(filler, solid());
        }
        let place = |inner: &mut lavashell_draw::LeafDraft| {
            inner.transformed(shift, |moved| moved.place_retained(leaf));
        };
        match outer_clip {
            Some(clip) => frame.clipped(clip, place),
            None => place(frame),
        }
    });
    let plan = FramePlanner::default().plan(draft.finish_borrowed())?;
    packer.pack_plan(&plan, &NoExternalImages, OutputHeadroom::Unbounded, true)?;
    let key = LeafKey {
        id: leaf.id().clone(),
        occurrence: 0,
    };
    Ok(packer
        .space
        .leaf(&key)
        .map(|resident| Arc::clone(&resident.packed)))
}

#[test]
fn retained_leaf_repacks_when_placement_curved_clip_toggles_for_axis_shapes()
-> Result<(), GpuDrawError> {
    let card = RoundedRect::new(
        PixelRect::from_origin_size(0.0, 0.0, 80.0, 50.0)?,
        CornerRadii::uniform(12.0)?,
    );
    let leaf = RetainedLeaf::record(|recorded| {
        recorded.fill_rounded_rect(card, solid());
    })?;
    let mut packer = SurfacePacker::new(256)?;

    let unclipped = pack_retained_leaf(&mut packer, &leaf, [20.0, 20.0], None)?;
    assert!(unclipped.is_some());
    let sharp_clip = RoundedRect::sharp(PixelRect::from_edges(10.0, 10.0, 200.0, 200.0)?);
    let with_sharp_clip = pack_retained_leaf(&mut packer, &leaf, [20.0, 40.0], Some(sharp_clip))?;
    assert!(
        unclipped
            .as_ref()
            .zip(with_sharp_clip.as_ref())
            .is_some_and(|(a, b)| Arc::ptr_eq(a, b))
    );

    let rounded_clip = RoundedRect::new(
        PixelRect::from_edges(10.0, 10.0, 200.0, 200.0)?,
        CornerRadii::uniform(24.0)?,
    );
    let with_rounded_clip =
        pack_retained_leaf(&mut packer, &leaf, [20.0, 40.0], Some(rounded_clip))?;
    assert!(
        with_sharp_clip
            .as_ref()
            .zip(with_rounded_clip.as_ref())
            .is_some_and(|(a, b)| !Arc::ptr_eq(a, b))
    );

    let second_rounded_clip = RoundedRect::new(
        PixelRect::from_edges(12.0, 12.0, 196.0, 196.0)?,
        CornerRadii::uniform(20.0)?,
    );
    let still_rounded_clip =
        pack_retained_leaf(&mut packer, &leaf, [20.0, 48.0], Some(second_rounded_clip))?;
    assert!(
        with_rounded_clip
            .as_ref()
            .zip(still_rounded_clip.as_ref())
            .is_some_and(|(a, b)| Arc::ptr_eq(a, b))
    );

    let back_to_unclipped = pack_retained_leaf(&mut packer, &leaf, [20.0, 60.0], None)?;
    assert!(
        still_rounded_clip
            .as_ref()
            .zip(back_to_unclipped.as_ref())
            .is_some_and(|(a, b)| !Arc::ptr_eq(a, b))
    );
    Ok(())
}

#[test]
fn retained_leaf_reuses_body_when_curved_placement_clip_toggles_on_ineligible_ops()
-> Result<(), GpuDrawError> {
    let sharp = RoundedRect::sharp(PixelRect::from_origin_size(0.0, 0.0, 60.0, 40.0)?);
    let card = RoundedRect::new(
        PixelRect::from_origin_size(0.0, 0.0, 60.0, 40.0)?,
        CornerRadii::uniform(12.0)?,
    );
    let local_clip = RoundedRect::new(
        PixelRect::from_origin_size(0.0, 0.0, 60.0, 40.0)?,
        CornerRadii::uniform(18.0)?,
    );
    let drawn_shadow = RoundedShadow {
        caster: card,
        sigma: PositiveScalar::new(2.0)?,
        color: WorkingColor::from_srgb_u8(0, 0, 0, 140),
        interior: ShadowInterior::Drawn,
    };
    let rotation = AffineTransform::rotation(0.25)?;
    let leaf = RetainedLeaf::record(|recorded| {
        recorded.fill_rounded_rect(sharp, solid());
        recorded.transformed(rotation, |rotated| {
            rotated.fill_rounded_rect(card, solid());
        });
        recorded.clipped(local_clip, |clipped| {
            clipped.fill_rounded_rect(card, solid());
        });
        recorded.rounded_shadow(drawn_shadow);
    })?;
    let mut packer = SurfacePacker::new(256)?;

    let unclipped = pack_retained_leaf(&mut packer, &leaf, [40.0, 40.0], None)?;
    let rounded_clip = RoundedRect::new(
        PixelRect::from_edges(10.0, 10.0, 220.0, 220.0)?,
        CornerRadii::uniform(24.0)?,
    );
    let with_rounded_clip =
        pack_retained_leaf(&mut packer, &leaf, [40.0, 56.0], Some(rounded_clip))?;
    let back_to_unclipped = pack_retained_leaf(&mut packer, &leaf, [40.0, 72.0], None)?;
    assert!(
        unclipped
            .as_ref()
            .zip(with_rounded_clip.as_ref())
            .is_some_and(|(a, b)| Arc::ptr_eq(a, b))
    );
    assert!(
        unclipped
            .as_ref()
            .zip(back_to_unclipped.as_ref())
            .is_some_and(|(a, b)| Arc::ptr_eq(a, b))
    );
    Ok(())
}
