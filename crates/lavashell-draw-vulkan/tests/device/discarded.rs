// SPDX-License-Identifier: GPL-3.0-only
use super::{
    VulkanTestFailure, draw_planned, parity_on, record, rounded, with_test_device, working_of,
};
use lavashell_draw::{
    BackdropBlur, BlurEdgeMode, DrawError, FrameSession, Group, LeafDraft, OutputColorSpace, Paint,
    PixelExtent, PositiveScalar, RoundedRect, UnitInterval, WorkingColor, WorkingImage,
};

struct Frosting {
    bars: [RoundedRect; 2],
    card: RoundedRect,
    whole: RoundedRect,
    frost: BackdropBlur,
    fade: Group,
}

fn solid(r: u8, g: u8, b: u8, a: u8) -> Paint {
    Paint::solid(WorkingColor::from_srgb_u8(r, g, b, a))
}

impl Frosting {
    fn new() -> Result<Self, DrawError> {
        Ok(Self {
            bars: [
                rounded([4.0, 4.0, 18.0, 60.0], 3.0)?,
                rounded([26.0, 4.0, 40.0, 60.0], 3.0)?,
            ],
            card: rounded([20.0, 20.0, 44.0, 44.0], 4.0)?,
            whole: rounded([0.0, 0.0, 64.0, 64.0], 0.0)?,
            frost: BackdropBlur {
                region: rounded([8.3, 10.6, 56.4, 52.2], 8.0)?,
                sigma: PositiveScalar::new(3.0)?,
                edge_mode: BlurEdgeMode::Clamp,
                tint: Some(WorkingColor::from_srgb_u8(255, 255, 255, 45)),
            },
            fade: Group::with_opacity(UnitInterval::new(0.6)?),
        })
    }

    fn measured(&self, leaf: &mut LeafDraft) {
        leaf.fill_rounded_rect(self.whole, solid(200, 30, 160, 255));
        leaf.fill_rounded_rect(self.card, solid(250, 240, 90, 220));
        leaf.backdrop_blur(self.frost);
    }

    fn draw(&self, leaf: &mut LeafDraft, with_discarded: bool) {
        let discard = |leaf: &mut LeafDraft| {
            if with_discarded {
                leaf.discarded(|scratch| self.measured(scratch));
            }
        };
        leaf.fill_rounded_rect(self.bars[0], solid(240, 80, 60, 160));
        discard(leaf);
        leaf.fill_rounded_rect(self.bars[1], solid(70, 220, 110, 200));
        leaf.grouped(self.fade.clone(), |faded| {
            faded.backdrop_blur(self.frost);
            discard(faded);
            faded.fill_rounded_rect(self.card, solid(60, 110, 240, 150));
        });
    }
}

#[test]
fn a_discarded_scope_leaves_every_pixel_of_the_vulkan_target_as_drawn_without_it()
-> Result<(), VulkanTestFailure> {
    let frosting = Frosting::new()?;
    let extent = PixelExtent::new(64, 64)?;
    with_test_device(|test_device| {
        let mut drawn = |with_discarded| -> Result<WorkingImage, VulkanTestFailure> {
            let mut session = FrameSession::default();
            let scene = record(&mut session, extent, |draft| {
                draft.draw(|leaf| frosting.draw(leaf, with_discarded));
            });
            parity_on(test_device, scene)?.assert_within_bounds("discarded scopes");
            let space = OutputColorSpace::WorkingRgba16F;
            let (_plan, frame) = draw_planned(&mut test_device.backend, scene, space)?;
            Ok(working_of(&frame)?.clone())
        };
        let (with, without) = (drawn(true)?, drawn(false)?);
        assert!(
            with == without,
            "a discarded scope changed the Vulkan target"
        );
        Ok(())
    })
}

#[test]
fn a_discarded_backdrop_inside_a_fade_reads_through_the_fade_like_the_same_backdrop_on_the_target()
-> Result<(), VulkanTestFailure> {
    let frosting = Frosting::new()?;
    let extent = PixelExtent::new(64, 64)?;
    with_test_device(|test_device| {
        let mut draw_calls = |second: fn(&mut LeafDraft, BackdropBlur)| {
            let mut session = FrameSession::default();
            let scene = record(&mut session, extent, |draft| {
                draft.draw(|leaf| {
                    leaf.fill_rounded_rect(frosting.bars[0], solid(240, 80, 60, 160));
                    leaf.grouped(frosting.fade.clone(), |faded| {
                        faded.backdrop_blur(frosting.frost);
                        second(faded, frosting.frost);
                    });
                });
            });
            let space = OutputColorSpace::WorkingRgba16F;
            let (_plan, frame) = draw_planned(&mut test_device.backend, scene, space)?;
            Ok::<usize, VulkanTestFailure>(frame.metrics.draw_calls)
        };
        let alone = draw_calls(|_, _| {})?;
        let on_the_target = draw_calls(LeafDraft::backdrop_blur)?;
        let discarded =
            draw_calls(|leaf, frost| leaf.discarded(|scratch| scratch.backdrop_blur(frost)))?;
        let copy_the_scratch_target_starts_from = 1;
        assert_eq!(
            discarded - alone,
            on_the_target - alone + copy_the_scratch_target_starts_from
        );
        Ok(())
    })
}

#[test]
fn a_fade_holding_a_backdrop_after_a_draw_inside_a_discarded_scope_keeps_parity_with_the_reference()
-> Result<(), VulkanTestFailure> {
    let frosting = Frosting::new()?;
    let extent = PixelExtent::new(64, 64)?;
    with_test_device(|test_device| {
        let mut session = FrameSession::default();
        let scene = record(&mut session, extent, |draft| {
            draft.draw(|leaf| {
                leaf.fill_rounded_rect(frosting.bars[0], solid(240, 80, 60, 160));
                leaf.discarded(|scratch| {
                    scratch.fill_rounded_rect(frosting.whole, solid(200, 30, 160, 255));
                    scratch.grouped(frosting.fade.clone(), |faded| {
                        faded.backdrop_blur(frosting.frost);
                    });
                });
                leaf.fill_rounded_rect(frosting.card, solid(60, 110, 240, 150));
            });
        });
        parity_on(test_device, scene)?.assert_within_bounds("a fade inside a discarded scope");
        Ok(())
    })
}
