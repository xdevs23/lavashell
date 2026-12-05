// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::bridge::{BridgeError, Recording};
use crate::effect_registry::{DrawTarget, Effect, register_effect};
use lavashell_draw::{CornerRadii, LeafDraft, Paint, PixelRect, RoundedRect, WorkingColor};
use lavashell_effect_quality::{EffectId, OfferedVariant, VariantId, VariantQuality};

const OFFERED: [(VariantId, VariantQuality, [u8; 3]); 3] = [
    (VariantId(1), VariantQuality(0), [255, 40, 0]),
    (VariantId(2), VariantQuality(2), [0, 90, 255]),
    (VariantId(3), VariantQuality(1), [20, 200, 60]),
];

fn color_of(variant: VariantId) -> Option<WorkingColor> {
    (OFFERED.iter())
        .find(|(offered, _, _)| *offered == variant)
        .map(|(_, _, [red, green, blue])| WorkingColor::from_srgb_u8(*red, *green, *blue, 255))
}

struct ColoredCard {
    card: RoundedRect,
}

impl Effect for ColoredCard {
    fn variants(&self, _: &DrawCommand, _: DrawTarget, _: &ProgramLayer) -> Vec<OfferedVariant> {
        (OFFERED.iter())
            .map(|(variant, quality, _)| OfferedVariant {
                variant: *variant,
                quality: *quality,
            })
            .collect()
    }

    fn record(
        &self,
        _: &DrawCommand,
        variant: VariantId,
        _: &Recording<'_>,
        leaf: &mut LeafDraft,
    ) -> Result<(), BridgeError> {
        if let Some(color) = color_of(variant) {
            leaf.fill_rounded_rect(self.card, Paint::solid(color));
        }
        Ok(())
    }
}

#[test]
fn an_effect_draws_the_variant_of_the_highest_quality_it_offers() -> Result<(), TestError> {
    let card = RoundedRect::new(
        PixelRect::from_edges(4.0, 4.0, 20.0, 16.0)?,
        CornerRadii::uniform(0.0)?,
    );
    let mut screen = Screen::registered(40, 30, Affine::IDENTITY, |registered| {
        let circles = |command: &DrawCommand| matches!(command, DrawCommand::Circle { .. });
        register_effect(registered, EffectId(4100), circles, ColoredCard { card });
        Ok(())
    })?;
    let circle = DrawCommand::Circle {
        center: Point::new(10.dp(), 10.dp()),
        radius: 4.dp(),
        brush: Color::WHITE.into(),
    };
    screen.paint_all(&tree([leaf(1, None, vec![circle])?])?)?;
    let highest = color_of(VariantId(2)).ok_or(TestError::Unexpected("a colored variant"))?;
    assert_near(screen.pixel(10, 10), highest.to_premultiplied());
    Ok(())
}
