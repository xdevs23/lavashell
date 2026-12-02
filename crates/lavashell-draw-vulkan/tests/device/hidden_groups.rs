// SPDX-License-Identifier: GPL-3.0-only
use super::parity::solid;
use super::{VulkanTestFailure, parity_on, record, rounded, with_test_device};
use lavashell_draw::{
    BackdropBlur, BlendMode, BlurEdgeMode, FrameSession, Group, PixelExtent, PositiveScalar,
    UnitInterval, WorkingColor,
};

#[test]
fn vulkan_matches_reference_on_zero_opacity_groups_holding_a_backdrop_under_every_blend()
-> Result<(), VulkanTestFailure> {
    let bars = [
        rounded([4.0, 4.0, 18.0, 60.0], 3.0)?,
        rounded([26.0, 4.0, 40.0, 60.0], 3.0)?,
    ];
    let veil = BackdropBlur {
        region: rounded([0.0, 0.0, 64.0, 64.0], 0.0)?,
        sigma: PositiveScalar::new(6.0)?,
        edge_mode: BlurEdgeMode::Clamp,
        tint: Some(WorkingColor::from_srgb_u8(250, 250, 255, 90)),
    };
    let caret = rounded([30.0, 20.0, 32.0, 40.0], 0.0)?;
    with_test_device(|test_device| {
        for blend in BlendMode::ALL {
            let hidden = Group {
                blend,
                ..Group::with_opacity(UnitInterval::ZERO)
            };
            let mut session = FrameSession::default();
            let scene = record(&mut session, PixelExtent::new(64, 64)?, |draft| {
                draft.draw(|leaf| {
                    leaf.fill_rounded_rect(bars[0], solid(240, 80, 60, 255));
                    leaf.fill_rounded_rect(bars[1], solid(70, 220, 110, 200));
                    leaf.grouped(hidden, |grouped| {
                        grouped.backdrop_blur(veil);
                        grouped.fill_rounded_rect(caret, solid(255, 255, 255, 255));
                    });
                });
            });
            parity_on(test_device, scene)?.assert_within_bounds(&format!("hidden {blend:?}"));
        }
        Ok(())
    })
}
