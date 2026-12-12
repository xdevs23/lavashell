// SPDX-License-Identifier: GPL-3.0-only
use super::pack_support::pack_specialized;
use super::parity::solid;
use super::{VulkanTestFailure, parity_with_reference, record, rect, rounded};
use lavashell_draw::{
    BackdropBlur, BlendMode, BlurEdgeMode, FramePlanner, FrameSession, PixelExtent, PositiveScalar,
    RetainedLeaf, RoundedRect, WorkingColor,
};
use lavashell_draw_gpu::{Shading, Step};
use lavashell_draw_shaders::{BlendRoute, Brushing, MenuGroup};

#[test]
fn axis_rounded_glass_backdrops_use_overwrite_rects_and_axis_rounded_and_match_reference()
-> Result<(), VulkanTestFailure> {
    let extent = PixelExtent::new(256, 320)?;
    let full = RoundedRect::sharp(rect(0.0, 0.0, 256.0, 320.0)?);
    let stripe_a = RoundedRect::sharp(rect(0.0, 20.0, 256.0, 72.0)?);
    let stripe_b = RoundedRect::sharp(rect(0.0, 200.0, 256.0, 280.0)?);
    let top_bar = rounded([12.0, 12.0, 244.0, 96.0], 20.0)?;
    let bottom_dock = rounded([20.0, 196.0, 236.0, 304.0], 28.0)?;
    let badge = rounded([48.0, 224.0, 140.0, 276.0], 14.0)?;
    let sigma = PositiveScalar::new(10.0)?;
    let fractional_clip = RoundedRect::sharp(rect(36.5, 196.0, 220.5, 304.0)?);
    let dock_leaf = RetainedLeaf::record(|leaf| {
        leaf.backdrop_blur(BackdropBlur {
            region: bottom_dock,
            sigma,
            edge_mode: BlurEdgeMode::Clamp,
            tint: Some(WorkingColor::from_srgb_u8(255, 255, 255, 44)),
        });
    })?;

    let mut session = FrameSession::default();
    let scene = record(&mut session, extent, |draft| {
        draft.clear(WorkingColor::from_srgb_u8(12, 18, 34, 255));
        draft.draw(|leaf| {
            leaf.fill_rounded_rect(full, solid(24, 52, 118, 255));
            leaf.fill_rounded_rect(stripe_a, solid(235, 92, 48, 255));
            leaf.fill_rounded_rect(stripe_b, solid(42, 198, 134, 255));
            leaf.backdrop_blur(BackdropBlur {
                region: top_bar,
                sigma,
                edge_mode: BlurEdgeMode::Clamp,
                tint: None,
            });
            leaf.backdrop_blur(BackdropBlur {
                region: bottom_dock,
                sigma,
                edge_mode: BlurEdgeMode::Clamp,
                tint: Some(WorkingColor::from_srgb_u8(255, 255, 255, 44)),
            });
            leaf.fill_rounded_rect(badge, solid(245, 210, 80, 230));
        });
    });
    let plan = FramePlanner::default().plan(scene)?;
    let frame = pack_specialized(&plan)?;
    let layer_runs: Vec<_> = frame
        .steps
        .iter()
        .flat_map(Step::runs)
        .filter(|run| matches!(run.shading, Shading::Built(Brushing::Layer, _)))
        .map(|run| (run.shading, run.route))
        .collect();
    let rects = Shading::Built(Brushing::Layer, MenuGroup::Rects.group());
    let partial_rects = Shading::Built(Brushing::Layer, MenuGroup::PartialRects.group());
    let axis = Shading::Built(Brushing::Layer, MenuGroup::AxisRounded.group());
    let dual_src = BlendRoute::DualSource(BlendMode::Src);
    assert_eq!(
        layer_runs,
        [
            (rects, BlendRoute::Overwrite),
            (axis, dual_src),
            (rects, BlendRoute::Overwrite),
            (axis, dual_src),
        ]
    );
    parity_with_reference(scene)?.assert_within_bounds("axis rounded glass backdrops");

    let mut clipped_session = FrameSession::default();
    let clipped_scene = record(&mut clipped_session, extent, |draft| {
        draft.clear(WorkingColor::from_srgb_u8(12, 18, 34, 255));
        draft.draw(|leaf| {
            leaf.fill_rounded_rect(full, solid(24, 52, 118, 255));
            leaf.fill_rounded_rect(stripe_b, solid(42, 198, 134, 255));
            leaf.clipped(fractional_clip, |clipped| {
                clipped.place_retained(&dock_leaf);
            });
        });
    });
    let clipped_plan = FramePlanner::default().plan(clipped_scene)?;
    let clipped_frame = pack_specialized(&clipped_plan)?;
    let clipped_runs: Vec<_> = clipped_frame
        .steps
        .iter()
        .flat_map(Step::runs)
        .filter(|run| matches!(run.shading, Shading::Built(Brushing::Layer, _)))
        .map(|run| (run.shading, run.route))
        .collect();
    assert_eq!(clipped_runs, [(partial_rects, dual_src), (axis, dual_src)]);
    parity_with_reference(clipped_scene)?
        .assert_within_bounds("fractionally clipped axis rounded glass backdrop");
    Ok(())
}
