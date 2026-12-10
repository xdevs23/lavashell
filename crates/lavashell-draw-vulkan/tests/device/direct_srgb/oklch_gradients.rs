// SPDX-License-Identifier: GPL-3.0-only
use super::super::{VulkanTestFailure, record, rect};
use super::{
    DIRECT_SRGB_OUTPUT, MAX_EIGHT_BIT_DIFF, UNORM_OUTPUT, assert_parity, draw_on_held_target,
    draw_on_sampled_target, point, stop,
};
use lavashell_draw::{
    DrawError, FiniteScalar, FramePlanner, FrameSceneRef, FrameSession, GradientExtend,
    GradientKind, GradientSpec, GradientStops, HuePath, InterpolationSpace, OutputColorSpace,
    Paint, PixelExtent, PositiveScalar, RoundedRect, SweepDirection, WorkingColor,
};
use std::sync::Arc;

fn oklch_srgb_scene(session: &mut FrameSession) -> Result<FrameSceneRef<'_>, DrawError> {
    let two_stop_opaque = GradientStops::new(
        stop(0.0, [0xA8, 0x55, 0xF7, 255])?,
        vec![stop(1.0, [0x38, 0xBD, 0xF8, 255])?],
    )?;
    let three_stop_opaque = GradientStops::new(
        stop(0.0, [0x38, 0xBD, 0xF8, 255])?,
        vec![
            stop(0.5, [0x63, 0x66, 0xF1, 255])?,
            stop(1.0, [0xA8, 0x55, 0xF7, 255])?,
        ],
    )?;
    let hard_stops = GradientStops::new(
        stop(0.0, [0xA8, 0x55, 0xF7, 255])?,
        vec![
            stop(0.5, [0xA8, 0x55, 0xF7, 255])?,
            stop(0.5, [0x38, 0xBD, 0xF8, 255])?,
            stop(1.0, [0x38, 0xBD, 0xF8, 255])?,
        ],
    )?;
    let translucent_premul_safe = GradientStops::new(
        stop(0.0, [0x38, 0xBD, 0xF8, 200])?,
        vec![stop(1.0, [0x63, 0x66, 0xF1, 200])?],
    )?;

    let paints = [
        Paint::gradient(Arc::new(GradientSpec::new(
            GradientKind::Linear {
                start: point(8.0, 12.0)?,
                end: point(184.0, 44.0)?,
            },
            two_stop_opaque.clone(),
            GradientExtend::Clamp,
            InterpolationSpace::Oklch(HuePath::Shorter),
        )?)),
        Paint::gradient(Arc::new(GradientSpec::new(
            GradientKind::Linear {
                start: point(8.0, 56.0)?,
                end: point(184.0, 88.0)?,
            },
            three_stop_opaque,
            GradientExtend::Clamp,
            InterpolationSpace::Oklch(HuePath::Shorter),
        )?)),
        Paint::gradient(Arc::new(GradientSpec::new(
            GradientKind::Sweep {
                center: point(48.0, 144.0)?,
                start_angle: FiniteScalar::new(0.25)?,
                span: PositiveScalar::new(std::f64::consts::TAU)?,
                direction: SweepDirection::Clockwise,
            },
            two_stop_opaque,
            GradientExtend::Clamp,
            InterpolationSpace::Oklch(HuePath::Shorter),
        )?)),
        Paint::gradient(Arc::new(GradientSpec::new(
            GradientKind::Linear {
                start: point(104.0, 112.0)?,
                end: point(184.0, 176.0)?,
            },
            hard_stops,
            GradientExtend::Clamp,
            InterpolationSpace::Oklch(HuePath::Shorter),
        )?)),
        Paint::gradient(Arc::new(GradientSpec::new(
            GradientKind::Linear {
                start: point(8.0, 188.0)?,
                end: point(184.0, 212.0)?,
            },
            translucent_premul_safe,
            GradientExtend::Clamp,
            InterpolationSpace::Oklch(HuePath::Shorter),
        )?)),
    ];
    let slots = [
        RoundedRect::sharp(rect(8.0, 12.0, 184.0, 48.0)?),
        RoundedRect::sharp(rect(8.0, 56.0, 184.0, 92.0)?),
        RoundedRect::sharp(rect(8.0, 104.0, 88.0, 180.0)?),
        RoundedRect::sharp(rect(104.0, 104.0, 184.0, 180.0)?),
        RoundedRect::sharp(rect(8.0, 188.0, 184.0, 224.0)?),
    ];
    Ok(record(session, PixelExtent::new(192, 232)?, |draft| {
        draft.clear(WorkingColor::from_srgb_u8(16, 20, 28, 255));
        draft.draw(|leaf| {
            for (slot, paint) in slots.into_iter().zip(paints) {
                leaf.fill_rounded_rect(slot, paint);
            }
        });
    }))
}

#[test]
fn direct_srgb_renders_oklch_excursion_ramps_and_analytical_gradients_in_single_pass()
-> Result<(), VulkanTestFailure> {
    let mut session = FrameSession::default();
    let scene = oklch_srgb_scene(&mut session)?;
    let plan = FramePlanner::default().plan(scene)?;

    let (srgb_completed, srgb_pixels) = draw_on_sampled_target(DIRECT_SRGB_OUTPUT, &plan)?;
    assert_eq!(srgb_completed.metrics.pass_count, 1);
    assert_parity(
        &srgb_pixels,
        scene,
        OutputColorSpace::SrgbRgba8EncodedOnWrite,
        MAX_EIGHT_BIT_DIFF,
        "direct srgb oklch excursion ramps and analytical gradients",
    )?;

    let (unorm_completed, unorm_pixels) = draw_on_held_target(UNORM_OUTPUT, &plan)?;
    assert_eq!(unorm_completed.metrics.pass_count, 2);
    assert_parity(
        &unorm_pixels,
        scene,
        OutputColorSpace::SrgbRgba8,
        MAX_EIGHT_BIT_DIFF,
        "unorm rec2020 oklch gradients",
    )?;
    Ok(())
}
