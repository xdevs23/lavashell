// SPDX-License-Identifier: GPL-3.0-only
use super::backdrop::{Mode, halved_sigma};
use super::*;
use crate::failure::DrawFailure;
use crate::test_error::TestError;
use lavashell_core::prelude::*;
use lavashell_core::units::{NonNegative, NonNegativeDp};
use lavashell_effect_quality::{
    EffectDraw, FrameBudget, FramePlan, GpuTime, Planned, QualityChooser, VariantOption,
    VariantQuality,
};
use lavashell_store::Store;
use std::time::Duration;

struct NoVariants;

impl Effect for NoVariants {
    fn variants(
        &self,
        _: &DrawCommand,
        _: DrawTarget,
        _: &lavashell_draw::ProgramLayer,
    ) -> Vec<OfferedVariant> {
        Vec::new()
    }

    fn record(
        &self,
        _: &DrawCommand,
        _: VariantId,
        _: &Recording<'_>,
        _: &mut LeafDraft,
    ) -> Result<(), BridgeError> {
        Ok(())
    }
}

#[test]
fn an_effect_registered_twice_is_refused_and_the_first_registration_stays() -> Result<(), TestError>
{
    let mut registry = EffectRegistry::default();
    let circle = |c: &DrawCommand| matches!(c, DrawCommand::Circle { .. });
    let shadow = |c: &DrawCommand| matches!(c, DrawCommand::Shadow { .. });
    registry.register_effect(EffectId(906), circle, NoVariants)?;
    let again = registry.register_effect(EffectId(906), shadow, NoVariants);
    assert!(matches!(
        again,
        Err(crate::Error::DuplicateEffect(EffectId(906)))
    ));
    let command = DrawCommand::Circle {
        center: Point::new(5.dp(), 5.dp()),
        radius: 3.dp(),
        brush: Color::WHITE.into(),
    };
    assert_eq!(registry.identify(&command), Some(EffectId(906)));
    Ok(())
}

#[test]
fn a_store_holding_an_effect_registered_twice_builds_no_painter() {
    let mut registered = Store::default();
    crate::register::register(&mut registered);
    crate::register::register(&mut registered);
    let painter = crate::Painter::new(
        &registered,
        &crate::test_font::no_system_fonts(),
        crate::test_surfaces::grayscale_text(),
    );
    assert!(matches!(
        painter,
        Err(crate::Error::DuplicateEffect(backdrop::ID))
    ));
}

#[test]
fn a_store_without_the_backdrop_effect_builds_no_painter() {
    let painter = crate::Painter::new(
        &Store::default(),
        &crate::test_font::no_system_fonts(),
        crate::test_surfaces::grayscale_text(),
    );
    assert!(matches!(
        painter,
        Err(crate::Error::UnregisteredEffect(backdrop::ID))
    ));
}

struct Choosing(VariantId);

impl lavashell_core::surface::PerSurface for Choosing {
    fn forget_surface(&mut self, _: SurfaceId) {}
}

impl QualityChooser for Choosing {
    fn choose(&mut self, _: FrameBudget, draws: &[EffectDraw]) -> FramePlan {
        let option = VariantOption {
            offered: OfferedVariant {
                variant: self.0,
                quality: VariantQuality(0),
            },
            gpu_time: GpuTime::default(),
        };
        FramePlan::for_draws(draws, |draw| draw.id, |_| Planned::Draw(option))
    }
}

fn unoffered_variants_left_out(chosen: VariantId) -> Result<u64, TestError> {
    let surface = SurfaceId::numbered(5);
    let mut registered = Store::default();
    crate::register::register(&mut registered);
    let mut painter = crate::Painter::new(
        &registered,
        &crate::test_font::no_system_fonts(),
        crate::test_surfaces::grayscale_text(),
    )?;
    painter.effect_quality(Choosing(chosen));
    let backdrop = DrawCommand::Backdrop {
        shape: Rect::new(Dp::ZERO, Dp::ZERO, 20.dp(), 20.dp()).into(),
        effect: Backdrop::blur(8.dp())?,
    };
    let tree = lavashell_core::scene::tree::SceneTree::with_leaf([backdrop])?;
    let budget = FrameBudget {
        surface,
        gpu_time: None,
    };
    let _first_plan = painter.plan_scene_effects(tree.at(Duration::ZERO), budget, Affine::IDENTITY);
    let extent = lavashell_draw::PixelExtent::new(20, 20)?;
    let frame = crate::SurfaceFrame {
        surface,
        tree: tree.at(Duration::ZERO),
        extent,
        dp_to_output: Affine::IDENTITY,
        damage: None,
        clear: Color::TRANSPARENT,
        outline: None,
        scene: None,
        streams: &crate::StreamFrames::default(),
        sequence: 1,
    };
    painter.paint_surface(frame, &mut lavashell_draw::ExecutionPlan::empty(extent))?;
    Ok(painter.failures.count(DrawFailure::UnofferedEffectVariant))
}

#[test]
fn a_backdrop_variant_the_effect_does_not_offer_is_left_out_with_its_failure()
-> Result<(), TestError> {
    assert_eq!(
        unoffered_variants_left_out(Mode::Blur { halvings: 0 }.variant())?,
        0
    );
    assert_eq!(unoffered_variants_left_out(VariantId(u64::MAX))?, 1);
    assert_eq!(
        unoffered_variants_left_out(Mode::Glass { halvings: 0 }.variant())?,
        1
    );
    Ok(())
}

#[test]
fn the_blur_halves_per_level_until_it_spans_less_than_a_device_pixel() -> Result<(), TestError> {
    let mut registered = Store::default();
    crate::register::register(&mut registered);
    let registry =
        EffectRegistry::registered_in(&registered, ProgramLayer::registered_in(&registered)?)?;
    let effect = Backdrop::blur(8.dp())?;
    let command = DrawCommand::Backdrop {
        shape: Rect::new(Dp::ZERO, Dp::ZERO, 20.dp(), 20.dp()).into(),
        effect,
    };
    let offered = registry.variants(backdrop::ID, &command, DrawTarget { pixels_per_dp: 0.5 });
    let modes: Vec<Mode> = (offered.iter())
        .filter_map(|offered| Mode::of(offered.variant))
        .collect();
    assert_eq!(
        modes,
        [
            Mode::Blur { halvings: 0 },
            Mode::Blur { halvings: 1 },
            Mode::Blur { halvings: 2 },
            Mode::Tint
        ]
    );
    assert_eq!(halved_sigma(&effect, 2) * 0.5, 1.0);
    let preferred = OfferedVariant::most_preferred(&offered).map(|offered| offered.variant);
    assert_eq!(
        preferred.and_then(Mode::of),
        Some(Mode::Blur { halvings: 0 })
    );
    Ok(())
}

#[test]
fn glass_comes_before_every_blur_once_its_lens_is_registered() -> Result<(), TestError> {
    let glass = Glass {
        refraction: NonNegativeDp::try_new(4.dp())?,
        dispersion: NonNegativeDp::ZERO,
        rim: NonNegative::try_new(0.5)?,
    };
    let command = DrawCommand::Backdrop {
        shape: Rect::new(Dp::ZERO, Dp::ZERO, 20.dp(), 20.dp()).into(),
        effect: Backdrop::glass(2.dp(), glass)?,
    };
    let offered = |registered: &Store| -> Result<Vec<OfferedVariant>, TestError> {
        let programs = ProgramLayer::registered_in(registered)?;
        Ok(
            (EffectRegistry::registered_in(registered, programs)?).variants(
                backdrop::ID,
                &command,
                DrawTarget { pixels_per_dp: 1.0 },
            ),
        )
    };
    let modes = |offered: &[OfferedVariant]| -> Vec<Mode> {
        (offered.iter())
            .filter_map(|offered| Mode::of(offered.variant))
            .collect()
    };
    let blur_and_tint = [
        Mode::Blur { halvings: 0 },
        Mode::Blur { halvings: 1 },
        Mode::Tint,
    ];
    let mut registered = Store::default();
    crate::register::register(&mut registered);
    assert_eq!(modes(&offered(&registered)?), blur_and_tint);
    lavashell_draw_glass::register::register(&mut registered);
    let with_lens = offered(&registered)?;
    let mut glass_first = vec![Mode::Glass { halvings: 0 }, Mode::Glass { halvings: 1 }];
    glass_first.extend(blur_and_tint);
    assert_eq!(modes(&with_lens), glass_first);
    let preferred = OfferedVariant::most_preferred(&with_lens).map(|offered| offered.variant);
    assert_eq!(
        preferred.and_then(Mode::of),
        Some(Mode::Glass { halvings: 0 })
    );
    Ok(())
}
