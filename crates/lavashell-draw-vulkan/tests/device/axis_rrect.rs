// SPDX-License-Identifier: GPL-3.0-only
use super::parity::solid;
use super::programs::{ProgramInput, ProgramsByInput};
use super::{
    VulkanTestFailure, on_target, parity_on_target, parity_with_reference, record, rect, rounded,
    with_test_device,
};
use lavashell_draw::{
    AffineTransform, CornerRadii, CornerRadius, DrawError, FrameSession, GradientExtend,
    GradientKind, GradientSpec, GradientStop, GradientStops, InterpolationSpace, Paint,
    PixelExtent, PositiveScalar, RetainedLeaf, RoundedRect, RoundedShadow, ShadowInterior,
    UnitInterval, VectorPoint, WorkingColor,
};
use std::sync::Arc;

fn gradient(extent: f64) -> Result<Paint, DrawError> {
    let stops = GradientStops::new(
        GradientStop::new(
            UnitInterval::ZERO,
            WorkingColor::from_srgb_u8(240, 85, 45, 255),
        ),
        vec![GradientStop::new(
            UnitInterval::ONE,
            WorkingColor::from_srgb_u8(40, 130, 245, 255),
        )],
    )?;
    Ok(Paint::gradient(Arc::new(GradientSpec::new(
        GradientKind::Linear {
            start: VectorPoint::new(0.0, 0.0)?,
            end: VectorPoint::new(extent, extent)?,
        },
        stops,
        GradientExtend::Clamp,
        InterpolationSpace::Oklab,
    )?)))
}

#[test]
fn vulkan_axis_rrect_matches_reference_across_radii_subpixel_bounds_and_sharp_clips()
-> Result<(), VulkanTestFailure> {
    let tiny = rounded([4.25, 4.75, 28.5, 26.25], 0.5)?;
    let small = rounded([34.3, 6.1, 68.7, 34.9], 2.0)?;
    let medium = rounded([74.5, 4.25, 134.25, 62.75], 16.0)?;
    let asymmetric = RoundedRect::new(
        rect(6.4, 38.6, 68.2, 92.3)?,
        CornerRadii::new(
            CornerRadius::elliptical(3.5, 14.0)?,
            CornerRadius::elliptical(22.0, 6.5)?,
            CornerRadius::elliptical(0.0, 0.0)?,
            CornerRadius::elliptical(11.0, 19.0)?,
        ),
    );
    let huge_orb = rounded([-1420.25, -1420.5, 119.75, 119.5], 770.0)?;
    let sharp_clip = RoundedRect::sharp(rect(12.25, 10.5, 132.75, 118.25)?);
    let grad = gradient(140.0)?;

    let mut session = FrameSession::default();
    let scene = record(&mut session, PixelExtent::new(144, 128)?, |draft| {
        draft.draw(|leaf| {
            leaf.fill_rounded_rect(huge_orb, grad.clone());
            leaf.clipped(sharp_clip, |clipped| {
                clipped.fill_rounded_rect(tiny, solid(230, 90, 60, 255));
                clipped.fill_rounded_rect(small, solid(90, 210, 120, 220));
                clipped.fill_rounded_rect(medium, grad);
                clipped.fill_rounded_rect(asymmetric, solid(110, 160, 250, 235));
            });
        });
    });
    parity_with_reference(scene)?.assert_within_bounds("axis rrect radii and sharp clip");
    Ok(())
}

#[test]
fn vulkan_axis_rrect_matches_reference_under_negative_scales() -> Result<(), VulkanTestFailure> {
    let asymmetric = RoundedRect::new(
        rect(4.25, 6.5, 44.75, 34.25)?,
        CornerRadii::new(
            CornerRadius::elliptical(2.0, 10.0)?,
            CornerRadius::elliptical(14.0, 4.0)?,
            CornerRadius::elliptical(0.0, 0.0)?,
            CornerRadius::elliptical(8.0, 12.0)?,
        ),
    );
    let flip_x = AffineTransform::new([-1.5, 0.0, 0.0, 1.25, 76.0, 4.0])?;
    let flip_y = AffineTransform::new([1.25, 0.0, 0.0, -1.5, 4.0, 116.0])?;
    let flip_both = AffineTransform::new([-1.0, 0.0, 0.0, -1.0, 124.0, 116.0])?;

    let mut session = FrameSession::default();
    let scene = record(&mut session, PixelExtent::new(128, 128)?, |draft| {
        draft.draw(|leaf| {
            leaf.transformed(flip_x, |t| {
                t.fill_rounded_rect(asymmetric, solid(235, 110, 70, 240));
            });
            leaf.transformed(flip_y, |t| {
                t.fill_rounded_rect(asymmetric, solid(70, 210, 130, 240));
            });
            leaf.transformed(flip_both, |t| {
                t.fill_rounded_rect(asymmetric, solid(80, 150, 245, 240));
            });
        });
    });
    parity_with_reference(scene)?.assert_within_bounds("axis rrect negative scales");
    Ok(())
}

#[test]
fn vulkan_axis_band_and_fallback_band_match_reference() -> Result<(), VulkanTestFailure> {
    let outer_concentric = rounded([8.25, 8.5, 72.75, 64.25], 16.0)?;
    let inner_concentric = rounded([13.25, 13.5, 67.75, 59.25], 11.0)?;
    let outer_grad = rounded([78.0, 8.0, 138.0, 64.0], 14.0)?;
    let inner_grad = rounded([84.0, 14.0, 132.0, 58.0], 8.0)?;
    let outer_protruding = rounded([16.0, 74.0, 128.0, 122.0], 20.0)?;
    let inner_protruding = RoundedRect::sharp(rect(18.0, 76.0, 126.0, 120.0)?);
    let grad = gradient(144.0)?;

    let mut session = FrameSession::default();
    let scene = record(&mut session, PixelExtent::new(144, 128)?, |draft| {
        draft.draw(|leaf| {
            leaf.fill_band(outer_concentric, inner_concentric, solid(240, 180, 60, 230));
            leaf.fill_band(outer_grad, inner_grad, grad);
            leaf.fill_band(
                outer_protruding,
                inner_protruding,
                solid(120, 220, 240, 210),
            );
        });
    });
    parity_with_reference(scene)?.assert_within_bounds("axis band and fallback");
    Ok(())
}

#[test]
fn vulkan_axis_cutout_cached_shadow_matches_reference() -> Result<(), VulkanTestFailure> {
    let caster = RoundedRect::new(
        rect(48.25, 44.5, 148.75, 112.25)?,
        CornerRadii::new(
            CornerRadius::elliptical(14.0, 20.0)?,
            CornerRadius::elliptical(24.0, 12.0)?,
            CornerRadius::elliptical(18.0, 18.0)?,
            CornerRadius::elliptical(0.0, 0.0)?,
        ),
    );
    let sharp_clip = RoundedRect::sharp(rect(12.5, 10.25, 184.75, 146.5)?);
    let shadow = RoundedShadow {
        caster,
        sigma: PositiveScalar::new(24.0)?,
        color: WorkingColor::from_srgb_u8(255, 245, 225, 210),
        interior: ShadowInterior::Cut,
    };

    let mut session = FrameSession::default();
    let scene = record(&mut session, PixelExtent::new(192, 160)?, |draft| {
        draft.draw(|leaf| {
            leaf.clipped(sharp_clip, |clipped| {
                clipped.rounded_shadow(shadow);
            });
        });
    });
    parity_with_reference(scene)?.assert_within_bounds("axis cutout cached shadow");
    Ok(())
}

#[test]
fn vulkan_axis_rrect_program_paint_matches_reference() -> Result<(), VulkanTestFailure> {
    let programs = ProgramsByInput::new()?;
    let card = rounded([12.25, 14.5, 114.75, 86.25], 18.0)?;
    let mut session = FrameSession::default();
    let scene = record(&mut session, PixelExtent::new(128, 96)?, |draft| {
        draft.draw(|leaf| {
            programs.run(leaf, card, ProgramInput::Coverage);
        });
    });
    parity_with_reference(scene)?.assert_within_bounds("axis rrect coverage program");
    Ok(())
}

#[test]
fn vulkan_retained_leaf_matches_reference_when_placement_outline_clip_toggles()
-> Result<(), VulkanTestFailure> {
    let card = rounded([4.25, 6.5, 64.75, 48.25], 14.0)?;
    let outer_ring = rounded([10.0, 12.0, 58.0, 42.0], 10.0)?;
    let inner_ring = rounded([14.0, 16.0, 54.0, 38.0], 6.0)?;
    let shadow = RoundedShadow {
        caster: card,
        sigma: PositiveScalar::new(24.0)?,
        color: WorkingColor::from_srgb_u8(240, 230, 200, 180),
        interior: ShadowInterior::Cut,
    };
    let leaf = RetainedLeaf::record(|recorded| {
        recorded.rounded_shadow(shadow);
        recorded.fill_rounded_rect(card, solid(60, 110, 220, 235));
        recorded.fill_band(outer_ring, inner_ring, solid(245, 200, 70, 240));
    })?;
    let extent = PixelExtent::new(128, 128)?;
    let sharp_clip = RoundedRect::sharp(rect(16.0, 16.0, 112.0, 112.0)?);
    let rounded_clip = rounded([20.0, 20.0, 100.0, 96.0], 26.0)?;
    let frames = [
        ("unclipped initial", [24.0, 24.0], None),
        ("sharp clip reuse", [24.0, 32.0], Some(sharp_clip)),
        ("rounded clip appears", [24.0, 32.0], Some(rounded_clip)),
        ("unclipped restored", [28.0, 40.0], None),
    ];
    with_test_device(|test_device| {
        on_target(test_device, extent, |test_device, target| {
            for (name, [dx, dy], clip) in frames {
                let shift = AffineTransform::translation(dx, dy)?;
                let mut session = FrameSession::default();
                let scene = record(&mut session, extent, |draft| {
                    draft.draw(|root| {
                        let place = |inner: &mut lavashell_draw::LeafDraft| {
                            inner.transformed(shift, |moved| moved.place_retained(&leaf));
                        };
                        match clip {
                            Some(clip) => root.clipped(clip, place),
                            None => place(root),
                        }
                    });
                });
                parity_on_target(test_device, target, scene)?.assert_within_bounds(name);
            }
            Ok(())
        })
    })
}
