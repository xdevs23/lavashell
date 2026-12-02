// SPDX-License-Identifier: GPL-3.0-only
use crate::fonts::LoadedFonts;
use lavashell_core::prelude::*;
use lavashell_draw::{DrawError, UnitInterval};
use std::ops::RangeInclusive;

#[derive(Debug, PartialEq)]
pub(crate) enum WeightRendering {
    OneFace,
    TwoFaces {
        lighter: FontWeight,
        heavier: FontWeight,
        progress: UnitInterval,
    },
}

impl WeightRendering {
    pub fn showing(fonts: &LoadedFonts, style: &TextStyle<Dp>) -> Result<Self, DrawError> {
        Self::between(&fonts.face_weights(&style.family), style.weight)
    }

    fn between(
        face_weights: &[RangeInclusive<FontWeight>],
        weight: FontWeight,
    ) -> Result<Self, DrawError> {
        let shown = (face_weights.iter()).any(|weights| weights.contains(&weight));
        let lighter = (face_weights.iter())
            .map(|weights| *weights.end())
            .filter(|heaviest| *heaviest < weight)
            .max();
        let heavier = (face_weights.iter())
            .map(|weights| *weights.start())
            .filter(|lightest| *lightest > weight)
            .min();
        Ok(match (lighter, heavier) {
            (Some(lighter), Some(heavier)) if !shown => Self::TwoFaces {
                lighter,
                heavier,
                progress: UnitInterval::new(
                    (weight.get() - lighter.get()) / (heavier.get() - lighter.get()),
                )?,
            },
            _ => Self::OneFace,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::failure::Failures;
    use crate::test_error::TestError;
    use crate::test_font::{probe_style, static_test_faces, variable_beside_static_faces};

    fn weight(value: f64) -> Result<FontWeight, TestError> {
        Ok(FontWeight::try_new(value)?)
    }

    fn fixed(weights: &[FontWeight]) -> Vec<RangeInclusive<FontWeight>> {
        (weights.iter()).map(|&weight| weight..=weight).collect()
    }

    fn halfway(lighter: FontWeight, heavier: FontWeight) -> Result<WeightRendering, TestError> {
        Ok(WeightRendering::TwoFaces {
            lighter,
            heavier,
            progress: UnitInterval::new(0.5)?,
        })
    }

    #[test]
    fn a_weight_between_two_faces_shows_both_in_shares_of_its_distance_to_each()
    -> Result<(), TestError> {
        let faces = fixed(&[FontWeight::NORMAL, FontWeight::BOLD]);
        assert_eq!(
            WeightRendering::between(&faces, weight(475.0)?)?,
            WeightRendering::TwoFaces {
                lighter: FontWeight::NORMAL,
                heavier: FontWeight::BOLD,
                progress: UnitInterval::new(0.25)?,
            }
        );
        Ok(())
    }

    #[test]
    fn a_weight_of_a_face_or_beyond_every_face_shows_one_face() -> Result<(), TestError> {
        let faces = fixed(&[FontWeight::NORMAL, FontWeight::BOLD]);
        let one_face = WeightRendering::OneFace;
        assert_eq!(
            WeightRendering::between(&faces, FontWeight::BOLD)?,
            one_face
        );
        assert_eq!(WeightRendering::between(&faces, weight(800.0)?)?, one_face);
        Ok(())
    }

    #[test]
    fn a_family_without_faces_shows_one_face() -> Result<(), TestError> {
        assert_eq!(
            WeightRendering::between(&[], FontWeight::NORMAL)?,
            WeightRendering::OneFace
        );
        Ok(())
    }

    #[test]
    fn a_weight_inside_the_weight_axis_of_a_face_shows_that_face_beside_named_weights_around_it()
    -> Result<(), TestError> {
        let mut faces = vec![FontWeight::THIN..=FontWeight::BLACK];
        faces.extend(fixed(&[
            FontWeight::THIN,
            FontWeight::EXTRA_LIGHT,
            FontWeight::LIGHT,
            FontWeight::MEDIUM,
            FontWeight::SEMI_BOLD,
            FontWeight::BOLD,
            FontWeight::EXTRA_BOLD,
            FontWeight::BLACK,
        ]));
        for wanted in [FontWeight::NORMAL, weight(560.0)?] {
            assert_eq!(
                WeightRendering::between(&faces, wanted)?,
                WeightRendering::OneFace
            );
        }
        Ok(())
    }

    #[test]
    fn a_weight_between_the_end_of_a_weight_axis_and_a_heavier_face_shows_both()
    -> Result<(), TestError> {
        let faces = vec![
            FontWeight::THIN..=FontWeight::MEDIUM,
            FontWeight::BOLD..=FontWeight::BOLD,
        ];
        assert_eq!(
            WeightRendering::between(&faces, FontWeight::NORMAL)?,
            WeightRendering::OneFace
        );
        assert_eq!(
            WeightRendering::between(&faces, FontWeight::SEMI_BOLD)?,
            halfway(FontWeight::MEDIUM, FontWeight::BOLD)?
        );
        Ok(())
    }

    #[test]
    fn a_registered_family_shows_a_weight_its_variable_face_covers_with_one_face_beside_static_faces()
    -> Result<(), TestError> {
        let at = |value: f64| -> Result<TextStyle<Dp>, TestError> {
            Ok(TextStyle {
                weight: weight(value)?,
                ..probe_style()
            })
        };
        let mixed = variable_beside_static_faces()?.load(Failures::default())?;
        let only_static = static_test_faces()?.load(Failures::default())?;
        for wanted in [400.0, 550.0, 560.0] {
            assert_eq!(
                WeightRendering::showing(&mixed, &at(wanted)?)?,
                WeightRendering::OneFace
            );
        }
        assert_eq!(
            WeightRendering::showing(&only_static, &at(550.0)?)?,
            halfway(FontWeight::NORMAL, FontWeight::BOLD)?
        );
        Ok(())
    }
}
