// SPDX-License-Identifier: GPL-3.0-only
use super::backdrop::{Mode, halved_sigma};
use super::*;
use crate::test_error::TestError;
use lavashell_core::prelude::*;
use lavashell_core::units::{NonNegative, NonNegativeDp};
use lavashell_store::Store;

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

fn offered_variants(
    registry: &EffectRegistry,
    command: &DrawCommand,
    target: DrawTarget,
) -> Result<Vec<OfferedVariant>, TestError> {
    let definition = (registry.definition_of(command))
        .ok_or(TestError::Unexpected("an effect drawing the command"))?;
    Ok((definition.effect).variants(command, target, &registry.programs))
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
    let shadow = DrawCommand::Shadow {
        shape: Rect::new(Dp::ZERO, Dp::ZERO, 4.dp(), 4.dp()).into(),
        shadow: Shadow::new(Color::WHITE, 2.dp(), Point::new(Dp::ZERO, Dp::ZERO))?,
    };
    assert!(registry.definition_of(&command).is_some());
    assert!(registry.definition_of(&shadow).is_none());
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
    let offered = offered_variants(&registry, &command, DrawTarget { pixels_per_dp: 0.5 })?;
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
        let registry = EffectRegistry::registered_in(registered, programs)?;
        offered_variants(&registry, &command, DrawTarget { pixels_per_dp: 1.0 })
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
