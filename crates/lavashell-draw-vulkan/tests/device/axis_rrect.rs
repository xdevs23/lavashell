// SPDX-License-Identifier: GPL-3.0-only
mod outside_and_exact_clip;
mod radial_and_overwrite;

use super::direct_srgb::{
    DIRECT_SRGB_OUTPUT, MAX_EIGHT_BIT_DIFF, assert_parity, draw_on_sampled_target,
};
use super::images::{brush, patterned_image};
use super::pack_support::pack_specialized_in_space;
use super::parity::solid;
use super::programs::{ProgramInput, ProgramsByInput};
use super::{
    VulkanTestFailure, on_target, parity_on_target, parity_with_reference, record, rect, rounded,
    with_test_device,
};
use lavashell_draw::{
    AffineTransform, BlendMode, CornerRadii, CornerRadius, DrawError, FramePlanner, FrameSession,
    GradientExtend, GradientKind, GradientSpec, GradientStop, GradientStops, HuePath,
    ImageSampling, InterpolationSpace, NonNegativeScalar, OutputColorSpace, Paint, PixelExtent,
    PixelRect, PositiveScalar, RetainedLeaf, RoundedRect, RoundedRectShape, RoundedShadow,
    ShadowInterior, UnitInterval, VectorPoint, WorkingColor,
};
use lavashell_draw_gpu::{Shading, Step, WorkingSpace};
use lavashell_draw_shaders::{Brushing, MenuGroup};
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
    let extent = PixelExtent::new(352, 352)?;
    let sharp_clip = RoundedRect::sharp(rect(8.0, 8.0, 344.0, 344.0)?);
    let rounded_clip = rounded([8.0, 8.0, 344.0, 344.0], 20.0)?;
    let clip_bands =
        RoundedRectShape::new(rounded_clip, AffineTransform::IDENTITY)?.inscribed_bands()?;
    let enclosed_in_clip = |rect: PixelRect| {
        clip_bands.into_iter().flatten().any(|band| {
            band.min_x() <= rect.min_x()
                && band.min_y() <= rect.min_y()
                && rect.max_x() <= band.max_x()
                && rect.max_y() <= band.max_y()
        })
    };
    let shift_rect = |bounds: PixelRect, dx: f64, dy: f64| {
        rect(
            bounds.min_x() + dx,
            bounds.min_y() + dy,
            bounds.max_x() + dx,
            bounds.max_y() + dy,
        )
    };
    let shadow_bounds = card
        .rect
        .grown(NonNegativeScalar::new(shadow.reach(BlendMode::SrcOver))?)?
        .covered_pixels();
    assert!(!enclosed_in_clip(shift_rect(
        card.rect.covered_pixels(),
        8.0,
        8.0
    )?));
    assert!(enclosed_in_clip(shift_rect(shadow_bounds, 136.0, 140.0)?));
    let frames = [
        ("unclipped initial", [24.0, 24.0], None),
        ("sharp clip reuse", [24.0, 32.0], Some(sharp_clip)),
        ("rounded clip corner", [8.0, 8.0], Some(rounded_clip)),
        ("rounded clip enclosed", [136.0, 140.0], Some(rounded_clip)),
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

#[test]
fn vulkan_oklab_and_oklch_gradients_with_transformed_paint_and_clipped_placement_match_reference()
-> Result<(), VulkanTestFailure> {
    let oklab_stops = GradientStops::new(
        GradientStop::new(
            UnitInterval::ZERO,
            WorkingColor::from_srgb_u8(245, 70, 50, 255),
        ),
        vec![
            GradientStop::new(
                UnitInterval::new(0.5)?,
                WorkingColor::from_srgb_u8(50, 220, 140, 200),
            ),
            GradientStop::new(
                UnitInterval::ONE,
                WorkingColor::from_srgb_u8(45, 110, 250, 255),
            ),
        ],
    )?;
    let oklab = Paint::gradient(Arc::new(GradientSpec::new(
        GradientKind::Linear {
            start: VectorPoint::new(0.0, 0.0)?,
            end: VectorPoint::new(64.0, 40.0)?,
        },
        oklab_stops.clone(),
        GradientExtend::Mirror,
        InterpolationSpace::Oklab,
    )?));
    let oklch = Paint::gradient(Arc::new(GradientSpec::new(
        GradientKind::Radial {
            center: VectorPoint::new(32.0, 24.0)?,
            radius: PositiveScalar::new(36.0)?,
        },
        oklab_stops,
        GradientExtend::Repeat,
        InterpolationSpace::Oklch(HuePath::Longer),
    )?));
    let paint_transform = AffineTransform::translation(14.5, -9.25)?
        .concat(AffineTransform::rotation(0.45)?)?
        .concat(AffineTransform::scale(1.35, 0.75)?)?;
    let first = rounded([0.0, 0.0, 84.0, 62.0], 14.0)?;
    let second = rounded([10.0, 24.0, 96.0, 84.0], 16.0)?;
    let leaf = RetainedLeaf::record(|recorded| {
        recorded.transformed(paint_transform, |transformed| {
            transformed.fill_rounded_rect(first, oklab);
            transformed.fill_rounded_rect(second, oklch);
        });
    })?;
    let placement_clip = rounded([18.25, 14.5, 118.75, 106.25], 20.0)?;
    let placement_shift = AffineTransform::translation(12.0, 8.0)?;
    let mut session = FrameSession::default();
    let scene = record(&mut session, PixelExtent::new(136, 120)?, |draft| {
        draft.draw(|root| {
            root.clipped(placement_clip, |clipped| {
                clipped.transformed(placement_shift, |placed| placed.place_retained(&leaf));
            });
        });
    });
    parity_with_reference(scene)?
        .assert_within_bounds("oklab/oklch transformed paint and clipped placement");
    Ok(())
}

#[test]
fn vulkan_nearest_sampled_image_at_two_to_one_scale_matches_reference()
-> Result<(), VulkanTestFailure> {
    let hi_res = patterned_image(64, 48)?;
    let lo_res = patterned_image(32, 24)?;
    let downscaled = brush(&hi_res, rect(4.0, 6.0, 36.0, 30.0)?, ImageSampling::Nearest);
    let upscaled = brush(
        &lo_res,
        rect(40.0, 6.0, 104.0, 54.0)?,
        ImageSampling::Nearest,
    );
    let leaf = RetainedLeaf::record(|recorded| {
        recorded.draw_image(downscaled);
        recorded.draw_image(upscaled);
    })?;
    let placement_clip = rounded([8.0, 8.0, 124.0, 88.0], 14.0)?;
    let placement_shift = AffineTransform::translation(11.0, 13.0)?;
    let mut session = FrameSession::default();
    let scene = record(&mut session, PixelExtent::new(128, 96)?, |draft| {
        draft.draw(|root| {
            root.clipped(placement_clip, |clipped| {
                clipped.transformed(placement_shift, |placed| placed.place_retained(&leaf));
            });
        });
    });
    parity_with_reference(scene)?.assert_within_bounds("nearest 2:1 scaled image");
    Ok(())
}

fn built_groups_in(
    scene: lavashell_draw::FrameSceneRef<'_>,
    working_space: WorkingSpace,
) -> Result<Vec<(Brushing, lavashell_draw_shaders::ShaderGroup)>, VulkanTestFailure> {
    let plan = FramePlanner::default().plan(scene)?;
    Ok(pack_specialized_in_space(&plan, working_space)?
        .steps
        .iter()
        .flat_map(Step::runs)
        .filter_map(|run| match run.shading {
            Shading::Built(brushing, group) => Some((brushing, group)),
            Shading::Program(..) | Shading::External(..) => None,
        })
        .collect())
}

#[test]
fn vulkan_zero_edge_radial_circle_uses_full_cover_rects() -> Result<(), VulkanTestFailure> {
    let extent = PixelExtent::new(320, 320)?;
    let smooth_orb = rounded([-40.0, -40.0, 520.0, 520.0], 280.0)?;
    let smooth_stops = GradientStops::new(
        GradientStop::new(
            UnitInterval::ZERO,
            WorkingColor::from_srgb_u8(90, 140, 255, 90),
        ),
        vec![GradientStop::new(
            UnitInterval::ONE,
            WorkingColor::from_srgb_u8(90, 140, 255, 0),
        )],
    )?;
    let smooth_paint = Paint::gradient(Arc::new(GradientSpec::new(
        GradientKind::Radial {
            center: VectorPoint::new(240.0, 240.0)?,
            radius: PositiveScalar::new(280.0)?,
        },
        smooth_stops,
        GradientExtend::Clamp,
        InterpolationSpace::Srgb,
    )?));
    let inset_orb = rounded([16.0, 16.0, 216.0, 216.0], 100.0)?;
    let decal_stops = GradientStops::new(
        GradientStop::new(
            UnitInterval::ZERO,
            WorkingColor::from_srgb_u8(255, 110, 180, 140),
        ),
        vec![GradientStop::new(
            UnitInterval::ONE,
            WorkingColor::from_srgb_u8(255, 110, 180, 0),
        )],
    )?;
    let decal_paint = Paint::gradient(Arc::new(GradientSpec::new(
        GradientKind::Radial {
            center: VectorPoint::new(116.0, 116.0)?,
            radius: PositiveScalar::new(96.0)?,
        },
        decal_stops,
        GradientExtend::Decal,
        InterpolationSpace::Srgb,
    )?));
    let mut smooth_session = FrameSession::default();
    let smooth_scene = record(&mut smooth_session, extent, |draft| {
        draft.draw(|leaf| {
            leaf.fill_rounded_rect(smooth_orb, smooth_paint);
            leaf.fill_rounded_rect(inset_orb, decal_paint);
        });
    });
    let srgb_groups = built_groups_in(smooth_scene, WorkingSpace::LinearSrgb)?;
    assert!(
        !srgb_groups.is_empty()
            && srgb_groups
                .iter()
                .all(|&(brushing, group)| brushing == Brushing::Ramp
                    && group == MenuGroup::Rects.group()),
        "expected sRGB Ramp+Rects only, got {srgb_groups:?}"
    );
    let hdr_groups = built_groups_in(smooth_scene, WorkingSpace::LinearRec2020)?;
    assert!(
        hdr_groups
            .iter()
            .any(|&(.., group)| group == MenuGroup::AxisRounded.group()),
        "expected flush smooth orb in HDR to keep AxisRounded, got {hdr_groups:?}"
    );
    let plan = FramePlanner::default().plan(smooth_scene)?;
    let srgb_pixels = draw_on_sampled_target(DIRECT_SRGB_OUTPUT, &plan)?.1;
    assert_parity(
        &srgb_pixels,
        smooth_scene,
        OutputColorSpace::SrgbRgba8EncodedOnWrite,
        MAX_EIGHT_BIT_DIFF,
        "direct srgb zero-edge radial circles",
    )?;
    parity_with_reference(smooth_scene)?.assert_within_bounds("hdr zero-edge radial circles");
    Ok(())
}

#[test]
fn vulkan_sharp_edge_radial_circle_keeps_axis_rounded() -> Result<(), VulkanTestFailure> {
    let extent = PixelExtent::new(320, 320)?;
    let sharp_orb = rounded([100.0, 100.0, 220.0, 220.0], 60.0)?;
    let sharp_stops = GradientStops::new(
        GradientStop::new(
            UnitInterval::ZERO,
            WorkingColor::from_srgb_u8(245, 90, 50, 255),
        ),
        vec![GradientStop::new(
            UnitInterval::ONE,
            WorkingColor::from_srgb_u8(245, 90, 50, 0),
        )],
    )?;
    let sharp_paint = Paint::gradient(Arc::new(GradientSpec::new(
        GradientKind::Radial {
            center: VectorPoint::new(160.0, 160.0)?,
            radius: PositiveScalar::new(60.0)?,
        },
        sharp_stops,
        GradientExtend::Clamp,
        InterpolationSpace::Srgb,
    )?));
    let mut sharp_session = FrameSession::default();
    let sharp_scene = record(&mut sharp_session, extent, |draft| {
        draft.draw(|leaf| {
            leaf.fill_rounded_rect(sharp_orb, sharp_paint);
        });
    });
    let sharp_groups = built_groups_in(sharp_scene, WorkingSpace::LinearSrgb)?;
    assert!(
        sharp_groups
            .iter()
            .any(|&(.., group)| group == MenuGroup::AxisRounded.group()),
        "expected sharp radial circle to keep AxisRounded, got {sharp_groups:?}"
    );
    parity_with_reference(sharp_scene)?.assert_within_bounds("sharp-edge radial circle");
    Ok(())
}
