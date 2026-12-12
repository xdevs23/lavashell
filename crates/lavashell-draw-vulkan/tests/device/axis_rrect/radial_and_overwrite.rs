// SPDX-License-Identifier: GPL-3.0-only
use crate::direct_srgb::{
    DIRECT_SRGB_OUTPUT, MAX_EIGHT_BIT_DIFF, assert_parity, draw_on_sampled_target,
};
use crate::pack_support::pack_specialized_in_space;
use crate::parity::solid;
use crate::{VulkanTestFailure, parity_with_reference, record, rect, rounded};
use lavashell_draw::{
    AffineTransform, BlendMode, CornerRadii, CornerRadius, DrawError, FramePlanner, FrameSession,
    GradientExtend, GradientKind, GradientSpec, GradientStop, GradientStops, InterpolationSpace,
    OutputColorSpace, Paint, PixelExtent, PositiveScalar, RetainedLeaf, RoundedRect, UnitInterval,
    VectorPoint, WorkingColor,
};
use lavashell_draw_gpu::{Shading, Step, WorkingSpace};
use lavashell_draw_shaders::{BlendRoute, Brushing, MenuGroup, ShaderGroup};
use std::sync::Arc;

fn radial_fade_paint(center: [f64; 2], radius: f64, rgba: [u8; 4]) -> Result<Paint, DrawError> {
    let stops = GradientStops::new(
        GradientStop::new(
            UnitInterval::ZERO,
            WorkingColor::from_srgb_u8(rgba[0], rgba[1], rgba[2], rgba[3]),
        ),
        vec![GradientStop::new(
            UnitInterval::ONE,
            WorkingColor::from_srgb_u8(rgba[0], rgba[1], rgba[2], 0),
        )],
    )?;
    Ok(Paint::gradient(Arc::new(GradientSpec::new(
        GradientKind::Radial {
            center: VectorPoint::new(center[0], center[1])?,
            radius: PositiveScalar::new(radius)?,
        },
        stops,
        GradientExtend::Clamp,
        InterpolationSpace::Srgb,
    )?)))
}

fn built_routes_in(
    scene: lavashell_draw::FrameSceneRef<'_>,
    working_space: WorkingSpace,
) -> Result<Vec<(Brushing, ShaderGroup, BlendRoute)>, VulkanTestFailure> {
    let plan = FramePlanner::default().plan(scene)?;
    Ok(pack_specialized_in_space(&plan, working_space)?
        .steps
        .iter()
        .flat_map(Step::runs)
        .filter_map(|run| match run.shading {
            Shading::Built(brushing, group) => Some((brushing, group, run.route)),
            Shading::Program(..) | Shading::External(..) => None,
        })
        .collect())
}

#[test]
fn vulkan_offscreen_clipped_radial_orbs_use_full_cover_rects_and_match_reference()
-> Result<(), VulkanTestFailure> {
    let large_extent = PixelExtent::new(1440, 3120)?;
    let large_orb = rounded(
        [345.0 - 770.0, 600.0 - 770.0, 345.0 + 770.0, 600.0 + 770.0],
        770.0,
    )?;
    let large_paint = radial_fade_paint([345.0, 600.0], 770.0, [90, 140, 255, 102])?;
    let large_clip = RoundedRect::sharp(rect(0.0, 0.0, 1440.0, 3120.0)?);
    let mut large_session = FrameSession::default();
    let large_scene = record(&mut large_session, large_extent, |draft| {
        draft.draw(|leaf| {
            leaf.clipped(large_clip, |clipped| {
                clipped.fill_rounded_rect(large_orb, large_paint);
            });
        });
    });
    let large_routes = built_routes_in(large_scene, WorkingSpace::LinearSrgb)?;
    assert!(
        !large_routes.is_empty()
            && large_routes.iter().all(|&(brushing, group, _route)| {
                brushing == Brushing::Ramp && group == MenuGroup::Rects.group()
            }),
        "expected offscreen orb to emit Ramp+Rects only, got {large_routes:?}"
    );

    let extent = PixelExtent::new(256, 256)?;
    let viewport_orb = rounded(
        [60.0 - 180.0, 90.0 - 180.0, 60.0 + 180.0, 90.0 + 180.0],
        180.0,
    )?;
    let viewport_paint = radial_fade_paint([60.0, 90.0], 180.0, [90, 140, 255, 80])?;
    let scaled_orb = rounded([20.0 - 70.0, 50.0 - 70.0, 20.0 + 70.0, 50.0 + 70.0], 70.0)?;
    let scaled_paint = radial_fade_paint([20.0, 50.0], 70.0, [255, 110, 180, 72])?;
    let dpi_scale = AffineTransform::scale(3.0, 3.0)?;
    let straight_edge_orb = RoundedRect::new(
        rect(0.0, -50.0, 220.0, 310.0)?,
        CornerRadii::new(
            CornerRadius::ZERO,
            CornerRadius::circular(180.0)?,
            CornerRadius::circular(180.0)?,
            CornerRadius::ZERO,
        ),
    );
    let straight_edge_paint = radial_fade_paint([40.0, 130.0], 180.0, [70, 210, 160, 76])?;
    let mut small_session = FrameSession::default();
    let small_scene = record(&mut small_session, extent, |draft| {
        draft.draw(|leaf| {
            leaf.fill_rounded_rect(viewport_orb, viewport_paint);
            leaf.transformed(dpi_scale, |scaled| {
                scaled.fill_rounded_rect(scaled_orb, scaled_paint);
            });
            leaf.fill_rounded_rect(straight_edge_orb, straight_edge_paint);
        });
    });
    let small_routes = built_routes_in(small_scene, WorkingSpace::LinearSrgb)?;
    assert!(
        !small_routes.is_empty()
            && small_routes.iter().all(|&(brushing, group, _route)| {
                brushing == Brushing::Ramp && group == MenuGroup::Rects.group()
            }),
        "expected clipped/scaled orbs to emit Ramp+Rects only, got {small_routes:?}"
    );
    let plan = FramePlanner::default().plan(small_scene)?;
    let srgb_pixels = draw_on_sampled_target(DIRECT_SRGB_OUTPUT, &plan)?.1;
    assert_parity(
        &srgb_pixels,
        small_scene,
        OutputColorSpace::SrgbRgba8EncodedOnWrite,
        MAX_EIGHT_BIT_DIFF,
        "direct srgb offscreen-clipped radial orbs",
    )?;
    parity_with_reference(small_scene)?.assert_within_bounds("hdr offscreen-clipped radial orbs");

    let rounded_clip = rounded([16.0, 16.0, 240.0, 240.0], 48.0)?;
    let placement_paint = radial_fade_paint([60.0, 90.0], 180.0, [90, 140, 255, 80])?;
    let leaf = RetainedLeaf::record(|retained| {
        retained.fill_rounded_rect(viewport_orb, placement_paint);
    })?;
    let mut clipped_session = FrameSession::default();
    let clipped_scene = record(&mut clipped_session, extent, |draft| {
        draft.draw(|root| {
            root.clipped(rounded_clip, |clipped| clipped.place_retained(&leaf));
        });
    });
    let clipped_routes = built_routes_in(clipped_scene, WorkingSpace::LinearSrgb)?;
    assert!(
        clipped_routes
            .iter()
            .any(|&(_brushing, group, _route)| group != MenuGroup::Rects.group()),
        "expected rounded placement clip crossing orb to keep curved clip, got {clipped_routes:?}"
    );
    let clipped_plan = FramePlanner::default().plan(clipped_scene)?;
    let clipped_srgb = draw_on_sampled_target(DIRECT_SRGB_OUTPUT, &clipped_plan)?.1;
    assert_parity(
        &clipped_srgb,
        clipped_scene,
        OutputColorSpace::SrgbRgba8EncodedOnWrite,
        MAX_EIGHT_BIT_DIFF,
        "direct srgb rounded placement clip over radial orb",
    )?;
    Ok(())
}

#[test]
fn vulkan_opaque_ramp_interior_after_op_zero_overwrites_and_matches_reference()
-> Result<(), VulkanTestFailure> {
    let extent = PixelExtent::new(256, 256)?;
    let background = RoundedRect::sharp(rect(0.0, 0.0, 256.0, 256.0)?);
    let opaque_card = rounded([20.0, 20.0, 160.0, 160.0], 20.0)?;
    let translucent_card = rounded([100.0, 100.0, 236.0, 236.0], 20.0)?;
    let make_linear = |start: [f64; 2], end: [f64; 2], alpha: u8| -> Result<Paint, DrawError> {
        let stops = GradientStops::new(
            GradientStop::new(
                UnitInterval::ZERO,
                WorkingColor::from_srgb_u8(230, 80, 45, alpha),
            ),
            vec![GradientStop::new(
                UnitInterval::ONE,
                WorkingColor::from_srgb_u8(45, 130, 240, alpha),
            )],
        )?;
        Ok(Paint::gradient(Arc::new(GradientSpec::new(
            GradientKind::Linear {
                start: VectorPoint::new(start[0], start[1])?,
                end: VectorPoint::new(end[0], end[1])?,
            },
            stops,
            GradientExtend::Clamp,
            InterpolationSpace::Oklab,
        )?)))
    };
    let opaque_ramp = make_linear([20.0, 20.0], [160.0, 160.0], 255)?;
    let translucent_ramp = make_linear([100.0, 100.0], [236.0, 236.0], 210)?;
    let mut session = FrameSession::default();
    let scene = record(&mut session, extent, |draft| {
        draft.draw(|leaf| {
            leaf.fill_rounded_rect(background, solid(24, 28, 40, 255));
            leaf.fill_rounded_rect(opaque_card, opaque_ramp);
            leaf.fill_rounded_rect(translucent_card, translucent_ramp);
        });
    });
    let routes = built_routes_in(scene, WorkingSpace::LinearSrgb)?;
    assert!(
        routes.contains(&(
            Brushing::Ramp,
            MenuGroup::Rects.group(),
            BlendRoute::Overwrite,
        )),
        "expected opaque Ramp+Rects interior after op 0 to use Overwrite, got {routes:?}"
    );
    assert!(
        routes.contains(&(
            Brushing::Ramp,
            MenuGroup::Rects.group(),
            BlendRoute::SingleSource(BlendMode::SrcOver),
        )),
        "expected translucent Ramp+Rects interior to stay SingleSource(SrcOver), got {routes:?}"
    );
    let plan = FramePlanner::default().plan(scene)?;
    let srgb_pixels = draw_on_sampled_target(DIRECT_SRGB_OUTPUT, &plan)?.1;
    assert_parity(
        &srgb_pixels,
        scene,
        OutputColorSpace::SrgbRgba8EncodedOnWrite,
        MAX_EIGHT_BIT_DIFF,
        "direct srgb opaque ramp overwrite",
    )?;
    parity_with_reference(scene)?.assert_within_bounds("hdr opaque ramp overwrite");
    Ok(())
}
