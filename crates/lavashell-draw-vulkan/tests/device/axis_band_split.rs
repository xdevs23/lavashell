// SPDX-License-Identifier: GPL-3.0-only
use super::parity::solid;
use super::{VulkanTestFailure, parity_with_reference, record, rect, rounded};
use lavashell_draw::{
    CornerRadii, CornerRadius, DrawError, FrameSession, GradientExtend, GradientKind, GradientSpec,
    GradientStop, GradientStops, InterpolationSpace, Paint, PixelExtent, RoundedRect, UnitInterval,
    VectorPoint, WorkingColor,
};
use std::sync::Arc;

fn border_ramp(extent: PixelExtent) -> Result<Paint, DrawError> {
    let stops = GradientStops::new(
        GradientStop::new(
            UnitInterval::ZERO,
            WorkingColor::from_srgb_u8(28, 42, 92, 255),
        ),
        vec![
            GradientStop::new(
                UnitInterval::new(0.5)?,
                WorkingColor::from_srgb_u8(94, 52, 128, 255),
            ),
            GradientStop::new(
                UnitInterval::ONE,
                WorkingColor::from_srgb_u8(212, 118, 72, 255),
            ),
        ],
    )?;
    Ok(Paint::gradient(Arc::new(GradientSpec::new(
        GradientKind::Linear {
            start: VectorPoint::new(0.0, 0.0)?,
            end: VectorPoint::new(f64::from(extent.width()), f64::from(extent.height()))?,
        },
        stops,
        GradientExtend::Clamp,
        InterpolationSpace::Srgb,
    )?)))
}

#[test]
fn vulkan_split_axis_band_borders_match_reference() -> Result<(), VulkanTestFailure> {
    let extent = PixelExtent::new(256, 224)?;
    let border_1px_outer = rounded([8.0, 8.0, 118.0, 62.0], 12.0)?;
    let border_1px_inner = rounded([9.0, 9.0, 117.0, 61.0], 11.0)?;

    let border_1_5px_outer = rounded([132.0, 8.0, 244.0, 62.0], 14.0)?;
    let border_1_5px_inner = rounded([133.5, 9.5, 242.5, 60.5], 12.5)?;

    let border_2px_subpixel_outer = rounded([8.25, 72.75, 118.5, 134.25], 16.0)?;
    let border_2px_subpixel_inner = rounded([10.25, 74.75, 116.5, 132.25], 14.0)?;

    let border_4px_asym_outer = RoundedRect::new(
        rect(132.0, 72.0, 244.0, 136.0)?,
        CornerRadii::new(
            CornerRadius::elliptical(0.0, 0.0)?,
            CornerRadius::elliptical(22.0, 10.0)?,
            CornerRadius::elliptical(16.0, 20.0)?,
            CornerRadius::elliptical(10.0, 14.0)?,
        ),
    );
    let border_4px_asym_inner = RoundedRect::new(
        rect(136.0, 76.0, 240.0, 132.0)?,
        CornerRadii::new(
            CornerRadius::elliptical(0.0, 0.0)?,
            CornerRadius::elliptical(18.0, 6.0)?,
            CornerRadius::elliptical(12.0, 16.0)?,
            CornerRadius::elliptical(6.0, 10.0)?,
        ),
    );

    let pill_outer = rounded([8.0, 148.0, 148.0, 180.0], 16.0)?;
    let pill_inner = rounded([9.5, 149.5, 146.5, 178.5], 14.5)?;

    let clipped_outer = rounded([158.0, 146.0, 248.0, 214.0], 14.0)?;
    let clipped_inner = rounded([160.0, 148.0, 246.0, 212.0], 12.0)?;
    let clip_box = RoundedRect::sharp(rect(164.0, 144.0, 242.0, 190.0)?);
    let background = RoundedRect::sharp(rect(0.0, 0.0, 256.0, 224.0)?);
    let ramp = border_ramp(extent)?;

    let mut session = FrameSession::default();
    let scene = record(&mut session, extent, |draft| {
        draft.draw(|leaf| {
            leaf.fill_rounded_rect(background, solid(18, 22, 32, 255));
            leaf.fill_band(
                border_1px_outer,
                border_1px_inner,
                solid(235, 240, 250, 220),
            );
            leaf.fill_band(
                border_1_5px_outer,
                border_1_5px_inner,
                solid(110, 220, 180, 255),
            );
            leaf.fill_band(
                border_2px_subpixel_outer,
                border_2px_subpixel_inner,
                solid(250, 160, 80, 230),
            );
            leaf.fill_band(border_4px_asym_outer, border_4px_asym_inner, ramp);
            leaf.fill_band(pill_outer, pill_inner, solid(130, 170, 255, 240));
            leaf.clipped(clip_box, |clipped| {
                clipped.fill_band(clipped_outer, clipped_inner, solid(240, 95, 150, 255));
            });
        });
    });
    parity_with_reference(scene)?.assert_within_bounds("split axis band borders");
    Ok(())
}
