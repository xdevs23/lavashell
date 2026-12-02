// SPDX-License-Identifier: GPL-3.0-only
use super::parity::solid;
use super::programs::dimmed_layer;
use super::unaligned_effects::reported_and_forced;
use super::{VulkanTestFailure, on_test_device_with_render_areas, parity_on, record, rounded};
use lavashell_draw::{
    BackdropBlur, BlendMode, BlurEdgeMode, DestinationBlur, DrawError, FrameSession, Group,
    LeafDraft, NonNegativeScalar, PixelExtent, PositiveScalar, RoundedBox, RoundedRect,
    UnitInterval, WorkingColor,
};
use lavashell_draw_glass::{Optics, RoundedLens};

const WIDTH: u32 = 160;
const HEIGHT: u32 = 128;

struct Stripes(Vec<RoundedRect>);

impl Stripes {
    fn new() -> Result<Self, DrawError> {
        let stripes = (0..9_u8)
            .map(|column| {
                let left = 3.0 + 17.0 * f64::from(column);
                rounded([left, 5.0, left + 9.0, 123.0], 3.0)
            })
            .collect::<Result<_, _>>()?;
        Ok(Self(stripes))
    }

    fn draw(&self, leaf: &mut LeafDraft) {
        for (index, stripe) in (0_u8..).zip(&self.0) {
            leaf.fill_rounded_rect(*stripe, solid(240 - 20 * index, 60 + 18 * index, 90, 255));
        }
    }
}

fn assert_parity_over_stripes(
    scene_name: &str,
    draw: impl Fn(&mut LeafDraft),
) -> Result<(), VulkanTestFailure> {
    let stripes = Stripes::new()?;
    for render_areas in reported_and_forced()? {
        on_test_device_with_render_areas(render_areas, |test_device| {
            let mut session = FrameSession::default();
            let scene = record(&mut session, PixelExtent::new(WIDTH, HEIGHT)?, |draft| {
                draft.draw(|leaf| {
                    stripes.draw(leaf);
                    draw(leaf);
                });
            });
            parity_on(test_device, scene)
        })?
        .assert_within_bounds(&format!("{scene_name} on {render_areas:?}"));
    }
    Ok(())
}

fn frost(edges: [f64; 4]) -> Result<BackdropBlur, DrawError> {
    Ok(BackdropBlur {
        region: rounded(edges, 7.0)?,
        sigma: PositiveScalar::new(3.0)?,
        edge_mode: BlurEdgeMode::Clamp,
        tint: Some(WorkingColor::from_srgb_u8(255, 255, 255, 45)),
    })
}

#[test]
fn a_plus_group_adds_to_the_destination_copied_from_an_unaligned_rectangle()
-> Result<(), VulkanTestFailure> {
    let plus = Group {
        blend: BlendMode::Plus,
        ..Group::with_opacity(UnitInterval::ONE)
    };
    let card = rounded([21.0, 13.0, 93.0, 59.0], 6.0)?;
    assert_parity_over_stripes("a plus group", |leaf| {
        leaf.grouped(plus.clone(), |added| {
            added.fill_rounded_rect(card, solid(90, 120, 200, 160));
        });
    })
}

#[test]
fn a_backdrop_blur_blurs_the_backdrop_copied_from_an_unaligned_rectangle()
-> Result<(), VulkanTestFailure> {
    let frost = frost([29.0, 19.0, 117.0, 83.0])?;
    assert_parity_over_stripes("a backdrop blur", |leaf| leaf.backdrop_blur(frost))
}

#[test]
fn a_glass_lens_bends_the_backdrop_copied_from_an_unaligned_rectangle()
-> Result<(), VulkanTestFailure> {
    let optics = Optics {
        refraction: NonNegativeScalar::new(6.0)?,
        dispersion: NonNegativeScalar::new(2.0)?,
        rim: NonNegativeScalar::new(0.6)?,
    };
    let blur = Some(DestinationBlur {
        sigma: PositiveScalar::new(2.0)?,
        edge: BlurEdgeMode::Clamp,
    });
    let (lens, faded_lens) = (
        rounded([37.0, 21.0, 109.0, 77.0], 9.0)?,
        rounded([45.0, 85.0, 141.0, 119.0], 7.0)?,
    );
    let calls = (
        RoundedLens::call(optics, RoundedBox::of(&lens)?, blur)?,
        RoundedLens::call(optics, RoundedBox::of(&faded_lens)?, blur)?,
    );
    let fade = Group::with_opacity(UnitInterval::new(0.6)?);
    assert_parity_over_stripes("glass lenses", |leaf| {
        leaf.run_program(lens, calls.0.clone());
        leaf.grouped(fade.clone(), |faded| {
            faded.run_program(faded_lens, calls.1.clone());
        });
    })
}

#[test]
fn a_fade_starts_from_the_target_below_copied_from_an_unaligned_rectangle()
-> Result<(), VulkanTestFailure> {
    let fade = Group::with_opacity(UnitInterval::new(0.6)?);
    let card = rounded([27.0, 23.0, 101.0, 71.0], 5.0)?;
    let frost = frost([35.0, 31.0, 125.0, 93.0])?;
    assert_parity_over_stripes("a fade", |leaf| {
        leaf.grouped(fade.clone(), |faded| {
            faded.fill_rounded_rect(card, solid(250, 240, 90, 200));
            faded.backdrop_blur(frost);
        });
    })
}

#[test]
fn a_filtered_group_filters_the_layer_copied_from_an_unaligned_rectangle()
-> Result<(), VulkanTestFailure> {
    let dim = Group {
        program: Some(dimmed_layer()),
        ..Group::with_opacity(UnitInterval::ONE)
    };
    let (card, stripe) = (
        rounded([19.0, 11.0, 87.0, 69.0], 6.0)?,
        rounded([51.0, 7.0, 63.0, 117.0], 2.0)?,
    );
    assert_parity_over_stripes("a filtered group", |leaf| {
        leaf.grouped(dim.clone(), |dimmed| {
            dimmed.fill_rounded_rect(card, solid(90, 220, 140, 180));
            dimmed.fill_rounded_rect(stripe, solid(250, 240, 90, 220));
        });
    })
}
