// SPDX-License-Identifier: GPL-3.0-only
use crate::face::{FaceId, FontFace, FontInstance};
use crate::matching::{FaceStyle, FaceTraits, FaceWeight, Slope};
use crate::source::FamilyBinding;
use std::ops::RangeInclusive;

#[derive(Clone)]
pub(crate) struct AcceptedFace {
    pub id: FaceId,
    pub face: FontFace,
}

pub struct FontFamily {
    faces: Vec<AcceptedFace>,
    weight: Option<FaceWeight>,
    binding: FamilyBinding,
}

impl FontFamily {
    pub(crate) fn new(
        faces: Vec<AcceptedFace>,
        weight: Option<FaceWeight>,
        binding: FamilyBinding,
    ) -> Self {
        Self {
            faces,
            weight,
            binding,
        }
    }

    pub(crate) fn binding(&self) -> FamilyBinding {
        self.binding
    }

    #[must_use]
    pub fn face_weights(&self, slope: Slope) -> Vec<RangeInclusive<FaceWeight>> {
        if let Some(weight) = self.weight {
            return vec![weight..=weight];
        }
        let traits = || self.faces.iter().map(|accepted| accepted.face.traits());
        let closest = (traits())
            .map(|traits| traits.width_and_slope_closeness(slope))
            .min();
        (traits())
            .filter(|traits| Some(traits.width_and_slope_closeness(slope)) == closest)
            .map(FaceTraits::weights)
            .collect()
    }

    #[must_use]
    pub fn instance(&self, style: FaceStyle) -> Option<FontInstance> {
        let style = FaceStyle {
            weight: self.weight.unwrap_or(style.weight),
            ..style
        };
        (self.faces.iter())
            .min_by_key(|accepted| accepted.face.traits().closeness(style))
            .map(|accepted| accepted.instance(style))
    }
}

impl AcceptedFace {
    pub fn instance(&self, style: FaceStyle) -> FontInstance {
        self.face.instance(self.id, style)
    }
}
