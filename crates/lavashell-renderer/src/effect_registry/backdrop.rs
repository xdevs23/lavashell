// SPDX-License-Identifier: GPL-3.0-only
use super::{DrawTarget, Effect, register_effect};
use crate::bridge::backdrop::{lens_is_registered, record_blurred, record_glass};
use crate::bridge::{BridgeError, Recording};
use lavashell_core::prelude::{Backdrop, DrawCommand, Glass};
use lavashell_draw::{LeafDraft, ProgramLayer};
use lavashell_effect_quality::{EffectId, OfferedVariant, VariantQuality};
use lavashell_store::Store;
use std::iter;

pub(super) const ID: EffectId = EffectId(0x6261_636b_6472_6f70);

pub(crate) fn register(registered: &mut Store) {
    register_effect(
        registered,
        ID,
        |command| matches!(command, DrawCommand::Backdrop { .. }),
        BackdropEffect,
    );
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Mode {
    Glass { halvings: u8, glass: Glass },
    Blur { halvings: u8 },
    Tint,
}

impl Mode {
    fn quality(self) -> VariantQuality {
        let (kind, halvings) = match self {
            Self::Tint => (0, 0),
            Self::Blur { halvings } => (1, halvings),
            Self::Glass { halvings, .. } => (2, halvings),
        };
        VariantQuality(u32::from(u16::from_be_bytes([kind, u8::MAX - halvings])))
    }

    fn offered(self) -> OfferedVariant<Self> {
        OfferedVariant {
            variant: self,
            quality: self.quality(),
        }
    }
}

pub(super) fn halved_sigma(effect: &Backdrop, halvings: u8) -> f64 {
    effect.blur.get().get() * 0.5_f64.powi(i32::from(halvings))
}

fn halved_glass(glass: Glass, halvings: u8) -> Glass {
    Glass {
        refraction: glass.refraction.halved(halvings),
        dispersion: glass.dispersion.halved(halvings),
        ..glass
    }
}

fn drawn_glass(command: &DrawCommand, programs: &ProgramLayer) -> Option<Glass> {
    match command {
        DrawCommand::Backdrop {
            shape,
            effect: Backdrop {
                glass: Some(glass), ..
            },
        } if lens_is_registered(shape, programs) => Some(*glass),
        _ => None,
    }
}

pub(super) struct BackdropEffect;

impl Effect for BackdropEffect {
    type Variant = Mode;

    fn variants(
        &self,
        command: &DrawCommand,
        target: DrawTarget,
        programs: &ProgramLayer,
    ) -> Vec<OfferedVariant<Mode>> {
        let DrawCommand::Backdrop { effect, .. } = command else {
            return Vec::new();
        };
        let spans_a_pixel = |halvings: &u8| {
            let pixels = halved_sigma(effect, *halvings) * target.pixels_per_dp;
            pixels.is_finite() && pixels >= 1.0
        };
        let levels = iter::once(0).chain((1..=u8::MAX).take_while(spans_a_pixel));
        let glass_levels = levels.clone();
        let glass = (drawn_glass(command, programs).into_iter()).flat_map(move |glass| {
            (glass_levels.clone()).map(move |halvings| Mode::Glass { halvings, glass })
        });
        glass
            .chain(levels.map(|halvings| Mode::Blur { halvings }))
            .chain([Mode::Tint])
            .map(Mode::offered)
            .collect()
    }

    fn record(
        &self,
        command: &DrawCommand,
        variant: Mode,
        recording: &Recording<'_>,
        leaf: &mut LeafDraft,
    ) -> Result<(), BridgeError> {
        let DrawCommand::Backdrop { shape, effect } = command else {
            return Ok(());
        };
        match variant {
            Mode::Glass { halvings, glass } => record_glass(
                recording,
                shape,
                halved_glass(glass, halvings),
                halved_sigma(effect, halvings),
                leaf,
            ),
            Mode::Blur { halvings } => {
                record_blurred(recording, shape, halved_sigma(effect, halvings), leaf)
            }
            Mode::Tint => Ok(()),
        }
    }
}
