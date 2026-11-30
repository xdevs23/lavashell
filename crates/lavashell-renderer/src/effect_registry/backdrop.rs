// SPDX-License-Identifier: GPL-3.0-only
use super::{DrawTarget, Effect, register_effect};
use crate::bridge::backdrop::{lens_is_registered, record_blurred, record_glass};
use crate::bridge::{BridgeError, Recording};
use lavashell_core::prelude::{Backdrop, DrawCommand, Glass};
use lavashell_draw::{LeafDraft, ProgramLayer};
use lavashell_effect_quality::{EffectId, OfferedVariant, VariantId, VariantQuality};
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Mode {
    Glass { halvings: u8 },
    Blur { halvings: u8 },
    Tint,
}

#[derive(Clone, Copy)]
struct ModeCode {
    kind: u8,
    halvings: u8,
}

impl Mode {
    const fn code(self) -> ModeCode {
        match self {
            Self::Tint => ModeCode {
                kind: 0,
                halvings: 0,
            },
            Self::Blur { halvings } => ModeCode { kind: 1, halvings },
            Self::Glass { halvings } => ModeCode { kind: 2, halvings },
        }
    }

    pub(super) fn variant(self) -> VariantId {
        let ModeCode { kind, halvings } = self.code();
        VariantId(u64::from(u16::from_be_bytes([kind, halvings])))
    }

    pub(super) fn of(variant: VariantId) -> Option<Self> {
        let [.., halvings] = variant.0.to_be_bytes();
        [
            Self::Tint,
            Self::Blur { halvings },
            Self::Glass { halvings },
        ]
        .into_iter()
        .find(|mode| mode.variant() == variant)
    }

    fn quality(self) -> VariantQuality {
        let ModeCode { kind, halvings } = self.code();
        VariantQuality(u32::from(u16::from_be_bytes([kind, u8::MAX - halvings])))
    }

    fn offered(self) -> OfferedVariant {
        OfferedVariant {
            variant: self.variant(),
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

fn draws_glass(command: &DrawCommand, programs: &ProgramLayer) -> bool {
    matches!(command, DrawCommand::Backdrop { shape, effect: Backdrop { glass: Some(_), .. } }
        if lens_is_registered(shape, programs))
}

struct BackdropEffect;

impl Effect for BackdropEffect {
    fn variants(
        &self,
        command: &DrawCommand,
        target: DrawTarget,
        programs: &ProgramLayer,
    ) -> Vec<OfferedVariant> {
        let DrawCommand::Backdrop { effect, .. } = command else {
            return Vec::new();
        };
        let spans_a_pixel = |halvings: &u8| {
            let pixels = halved_sigma(effect, *halvings) * target.pixels_per_dp;
            pixels.is_finite() && pixels >= 1.0
        };
        let levels = iter::once(0).chain((1..=u8::MAX).take_while(spans_a_pixel));
        let glass = (draws_glass(command, programs)).then(|| levels.clone());
        (glass.into_iter().flatten())
            .map(|halvings| Mode::Glass { halvings })
            .chain(levels.map(|halvings| Mode::Blur { halvings }))
            .chain([Mode::Tint])
            .map(Mode::offered)
            .collect()
    }

    fn record(
        &self,
        command: &DrawCommand,
        variant: VariantId,
        recording: &Recording<'_>,
        leaf: &mut LeafDraft,
    ) -> Result<(), BridgeError> {
        let DrawCommand::Backdrop { shape, effect } = command else {
            return Ok(());
        };
        match (Mode::of(variant), effect.glass) {
            (Some(Mode::Glass { halvings }), Some(glass)) => record_glass(
                recording,
                shape,
                halved_glass(glass, halvings),
                halved_sigma(effect, halvings),
                leaf,
            ),
            (Some(Mode::Blur { halvings }), _) => {
                record_blurred(recording, shape, halved_sigma(effect, halvings), leaf)
            }
            (Some(Mode::Tint), _) => Ok(()),
            (Some(Mode::Glass { .. }), None) | (None, _) => Err(BridgeError::UnofferedVariant {
                effect: ID,
                variant,
            }),
        }
    }
}
