// SPDX-License-Identifier: GPL-3.0-only
use super::solid;
use crate::error::GpuDrawError;
use crate::instance_space::LeafKey;
use crate::packing::leaves::PackedLeaf;
use crate::packing::test_support::{NoExternalImages, SurfacePacker};
use lavashell_draw::{
    AffineTransform, Clip, ClipShape, ClipSide, CornerRadii, FramePlanner, FrameSession,
    OutputHeadroom, PixelExtent, PixelRect, PositiveScalar, RetainedLeaf, RoundedRect,
    RoundedShadow, ShadowInterior, WorkingColor,
};
use lavashell_test_draw_gpu::StandInSampling;
use std::sync::Arc;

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
        resident_id: leaf.resident_id().clone(),
        occurrence: 0,
    };
    Ok(packer
        .space
        .leaf(&key)
        .map(|resident| Arc::clone(&resident.packed)))
}

#[test]
fn retained_leaf_reuses_enclosed_axis_shapes_and_repacks_when_crossing_rounded_clip_corners()
-> Result<(), GpuDrawError> {
    let card = RoundedRect::new(
        PixelRect::from_origin_size(0.0, 0.0, 80.0, 50.0)?,
        CornerRadii::uniform(12.0)?,
    );
    let band_outer = RoundedRect::new(
        PixelRect::from_origin_size(0.0, 0.0, 80.0, 50.0)?,
        CornerRadii::uniform(12.0)?,
    );
    let band_inner = RoundedRect::new(
        PixelRect::from_origin_size(6.0, 6.0, 68.0, 38.0)?,
        CornerRadii::uniform(6.0)?,
    );
    let leaf = RetainedLeaf::record(|recorded| {
        recorded.fill_rounded_rect(card, solid());
        recorded.fill_band(band_outer, band_inner, solid());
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
    let enclosed_in_rounded_clip =
        pack_retained_leaf(&mut packer, &leaf, [20.0, 40.0], Some(rounded_clip))?;
    assert!(
        with_sharp_clip
            .as_ref()
            .zip(enclosed_in_rounded_clip.as_ref())
            .is_some_and(|(a, b)| Arc::ptr_eq(a, b))
    );

    let inside_corner_curve =
        pack_retained_leaf(&mut packer, &leaf, [14.0, 14.0], Some(rounded_clip))?;
    assert!(
        enclosed_in_rounded_clip
            .as_ref()
            .zip(inside_corner_curve.as_ref())
            .is_some_and(|(a, b)| Arc::ptr_eq(a, b))
    );

    let touching_corner = pack_retained_leaf(&mut packer, &leaf, [11.0, 11.0], Some(rounded_clip))?;
    assert!(
        inside_corner_curve
            .as_ref()
            .zip(touching_corner.as_ref())
            .is_some_and(|(a, b)| !Arc::ptr_eq(a, b))
    );

    let second_rounded_clip = RoundedRect::new(
        PixelRect::from_edges(12.0, 12.0, 196.0, 196.0)?,
        CornerRadii::uniform(20.0)?,
    );
    let still_touching_corner =
        pack_retained_leaf(&mut packer, &leaf, [13.0, 13.0], Some(second_rounded_clip))?;
    assert!(
        touching_corner
            .as_ref()
            .zip(still_touching_corner.as_ref())
            .is_some_and(|(a, b)| Arc::ptr_eq(a, b))
    );

    let back_inside_band =
        pack_retained_leaf(&mut packer, &leaf, [20.0, 50.0], Some(second_rounded_clip))?;
    assert!(
        still_touching_corner
            .as_ref()
            .zip(back_inside_band.as_ref())
            .is_some_and(|(a, b)| !Arc::ptr_eq(a, b))
    );

    let corner_again =
        pack_retained_leaf(&mut packer, &leaf, [13.0, 13.0], Some(second_rounded_clip))?;
    assert!(
        back_inside_band
            .as_ref()
            .zip(corner_again.as_ref())
            .is_some_and(|(a, b)| !Arc::ptr_eq(a, b))
    );

    let back_to_unclipped = pack_retained_leaf(&mut packer, &leaf, [20.0, 60.0], None)?;
    assert!(
        corner_again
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

#[test]
fn retained_leaf_with_matching_rounded_placement_clip_reuses_exact_match_and_repacks_when_shifted()
-> Result<(), GpuDrawError> {
    let pill = RoundedRect::new(
        PixelRect::from_origin_size(0.0, 0.0, 80.0, 40.0)?,
        CornerRadii::uniform(12.0)?,
    );
    let inner = RoundedRect::new(
        PixelRect::from_origin_size(4.0, 4.0, 72.0, 32.0)?,
        CornerRadii::uniform(8.0)?,
    );
    let leaf = RetainedLeaf::record(|recorded| {
        recorded.fill_rounded_rect(pill, solid());
        recorded.fill_band(pill, inner, solid());
    })?;
    let clip = RoundedRect::new(
        PixelRect::from_edges(20.0, 20.0, 100.0, 60.0)?,
        CornerRadii::uniform(12.0)?,
    );
    let mut packer = SurfacePacker::new(256)?;

    let aligned = pack_retained_leaf(&mut packer, &leaf, [20.0, 20.0], Some(clip))?;
    let shifted_out = pack_retained_leaf(&mut packer, &leaf, [21.0, 20.0], Some(clip))?;
    assert!(
        aligned
            .as_ref()
            .zip(shifted_out.as_ref())
            .is_some_and(|(a, b)| !Arc::ptr_eq(a, b))
    );
    let aligned_again = pack_retained_leaf(&mut packer, &leaf, [20.0, 20.0], Some(clip))?;
    assert!(
        shifted_out
            .as_ref()
            .zip(aligned_again.as_ref())
            .is_some_and(|(a, b)| !Arc::ptr_eq(a, b))
    );
    let matching_shifted_clip = RoundedRect::new(
        PixelRect::from_edges(40.0, 30.0, 120.0, 70.0)?,
        CornerRadii::uniform(12.0)?,
    );
    let reused_aligned = pack_retained_leaf(
        &mut packer,
        &leaf,
        [40.0, 30.0],
        Some(matching_shifted_clip),
    )?;
    assert!(
        aligned_again
            .as_ref()
            .zip(reused_aligned.as_ref())
            .is_some_and(|(a, b)| Arc::ptr_eq(a, b))
    );
    Ok(())
}

#[test]
fn retained_leaf_promoted_from_placement_clip_reuses_on_rigid_shift_and_repacks_when_clip_changes()
-> Result<(), GpuDrawError> {
    let sharp = RoundedRect::sharp(PixelRect::from_origin_size(0.0, 0.0, 100.0, 100.0)?);
    let leaf = RetainedLeaf::record(|recorded| {
        recorded.fill_rounded_rect(sharp, solid());
    })?;
    let clip_a = RoundedRect::new(
        PixelRect::from_edges(20.0, 20.0, 120.0, 120.0)?,
        CornerRadii::uniform(20.0)?,
    );
    let clip_a_shifted = RoundedRect::new(
        PixelRect::from_edges(60.0, 40.0, 160.0, 140.0)?,
        CornerRadii::uniform(20.0)?,
    );
    let clip_b = RoundedRect::new(
        PixelRect::from_edges(60.0, 40.0, 160.0, 140.0)?,
        CornerRadii::uniform(10.0)?,
    );
    let mut packer = SurfacePacker::new(256)?;

    let first = pack_retained_leaf(&mut packer, &leaf, [20.0, 20.0], Some(clip_a))?;
    let rigid_shifted = pack_retained_leaf(&mut packer, &leaf, [60.0, 40.0], Some(clip_a_shifted))?;
    assert!(
        first
            .as_ref()
            .zip(rigid_shifted.as_ref())
            .is_some_and(|(a, b)| Arc::ptr_eq(a, b))
    );

    let unclipped = pack_retained_leaf(&mut packer, &leaf, [60.0, 40.0], None)?;
    assert!(
        rigid_shifted
            .as_ref()
            .zip(unclipped.as_ref())
            .is_some_and(|(a, b)| !Arc::ptr_eq(a, b))
    );

    let different_radius = pack_retained_leaf(&mut packer, &leaf, [60.0, 40.0], Some(clip_b))?;
    assert!(
        unclipped
            .as_ref()
            .zip(different_radius.as_ref())
            .is_some_and(|(a, b)| !Arc::ptr_eq(a, b))
    );

    let relative_shift = pack_retained_leaf(&mut packer, &leaf, [70.0, 40.0], Some(clip_b))?;
    assert!(
        different_radius
            .as_ref()
            .zip(relative_shift.as_ref())
            .is_some_and(|(a, b)| !Arc::ptr_eq(a, b))
    );

    let cutout = Clip {
        shape: ClipShape::RoundedRect(RoundedRect::new(
            PixelRect::from_edges(90.0, 60.0, 120.0, 90.0)?,
            CornerRadii::uniform(6.0)?,
        )),
        side: ClipSide::Outside,
    };
    let mut session = FrameSession::default();
    let mut draft = session.begin(PixelExtent::new(256, 256)?);
    let shift = AffineTransform::translation(60.0, 40.0)?;
    draft.draw(|frame| {
        frame.clipped(clip_b, |inside| {
            inside.clipped(cutout, |around| {
                around.transformed(shift, |moved| moved.place_retained(&leaf));
            });
        });
    });
    let plan = FramePlanner::default().plan(draft.finish_borrowed())?;
    packer.pack_plan(&plan, &NoExternalImages, OutputHeadroom::Unbounded, true)?;
    let key = LeafKey {
        resident_id: leaf.resident_id().clone(),
        occurrence: 0,
    };
    let with_outline_clip = packer
        .space
        .leaf(&key)
        .map(|resident| Arc::clone(&resident.packed));
    assert!(
        different_radius
            .as_ref()
            .zip(with_outline_clip.as_ref())
            .is_some_and(|(a, b)| !Arc::ptr_eq(a, b))
    );
    Ok(())
}
