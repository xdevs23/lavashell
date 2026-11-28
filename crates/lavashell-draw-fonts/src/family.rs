// SPDX-License-Identifier: GPL-3.0-only
use crate::face::{FaceId, FontFace, FontInstance};
use crate::matching::{FaceStyle, FaceWeight, Slope};
use crate::source::FamilyBinding;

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

    pub(crate) fn face_ids(&self) -> Vec<FaceId> {
        self.faces.iter().map(|accepted| accepted.id).collect()
    }

    #[must_use]
    pub fn fixed_weights(&self, slope: Slope) -> Vec<FaceWeight> {
        (self.faces.iter())
            .map(|accepted| accepted.face.traits())
            .filter(|traits| traits.slopes.default == slope)
            .filter_map(|traits| traits.weight.fixed_value())
            .map(FaceWeight::new)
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
