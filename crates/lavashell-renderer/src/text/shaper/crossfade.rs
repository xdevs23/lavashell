// SPDX-License-Identifier: GPL-3.0-only
use super::Shaper;
use lavashell_core::prelude::*;
use std::ops::RangeInclusive;

#[derive(Debug, PartialEq)]
pub(crate) enum WeightRendering {
    OneFace,
    TwoFaces([FaceShare; 2]),
}

#[derive(Debug, PartialEq)]
pub(crate) struct FaceShare {
    pub weight: FontWeight,
    pub share_of_coverage: f64,
}

impl FaceShare {
    pub fn opaque_style(&self, style: &TextStyle<Dp>) -> TextStyle<Dp> {
        TextStyle {
            weight: self.weight,
            color: style.color.with_alpha(1.0),
            ..style.clone()
        }
    }
}

impl WeightRendering {
    fn between(face_weights: &[RangeInclusive<FontWeight>], weight: FontWeight) -> Self {
        let shown = (face_weights.iter()).any(|weights| weights.contains(&weight));
        let lighter = (face_weights.iter())
            .map(|weights| *weights.end())
            .filter(|heaviest| *heaviest < weight)
            .max();
        let heavier = (face_weights.iter())
            .map(|weights| *weights.start())
            .filter(|lightest| *lightest > weight)
            .min();
        match (lighter, heavier) {
            (Some(lighter), Some(heavier)) if !shown => {
                let heavier_share =
                    (weight.get() - lighter.get()) / (heavier.get() - lighter.get());
                Self::TwoFaces([
                    FaceShare {
                        weight: lighter,
                        share_of_coverage: 1.0 - heavier_share,
                    },
                    FaceShare {
                        weight: heavier,
                        share_of_coverage: heavier_share,
                    },
                ])
            }
            _ => Self::OneFace,
        }
    }
}

impl Shaper {
    pub(in crate::text) fn rendering_showing_weight(
        &self,
        style: &TextStyle<Dp>,
    ) -> WeightRendering {
        let face_weights = self.fonts.face_weights(&style.family);
        WeightRendering::between(&face_weights, style.weight)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_error::TestError;
    use crate::test_font::{probe_style, static_test_faces, variable_beside_static_faces};

    fn weight(value: f64) -> Result<FontWeight, TestError> {
        Ok(FontWeight::try_new(value)?)
    }

    fn fixed(weights: &[FontWeight]) -> Vec<RangeInclusive<FontWeight>> {
        (weights.iter()).map(|&weight| weight..=weight).collect()
    }

    fn halfway(lighter: FontWeight, heavier: FontWeight) -> WeightRendering {
        WeightRendering::TwoFaces([
            FaceShare {
                weight: lighter,
                share_of_coverage: 0.5,
            },
            FaceShare {
                weight: heavier,
                share_of_coverage: 0.5,
            },
        ])
    }

    #[test]
    fn a_weight_between_two_faces_shows_both_in_shares_of_its_distance_to_each()
    -> Result<(), TestError> {
        let faces = fixed(&[FontWeight::NORMAL, FontWeight::BOLD]);
        assert_eq!(
            WeightRendering::between(&faces, weight(475.0)?),
            WeightRendering::TwoFaces([
                FaceShare {
                    weight: FontWeight::NORMAL,
                    share_of_coverage: 0.75,
                },
                FaceShare {
                    weight: FontWeight::BOLD,
                    share_of_coverage: 0.25,
                },
            ])
        );
        Ok(())
    }

    #[test]
    fn a_weight_of_a_face_or_beyond_every_face_shows_one_face() -> Result<(), TestError> {
        let faces = fixed(&[FontWeight::NORMAL, FontWeight::BOLD]);
        let one_face = WeightRendering::OneFace;
        assert_eq!(WeightRendering::between(&faces, FontWeight::BOLD), one_face);
        assert_eq!(WeightRendering::between(&faces, weight(800.0)?), one_face);
        Ok(())
    }

    #[test]
    fn a_family_without_faces_shows_one_face() {
        assert_eq!(
            WeightRendering::between(&[], FontWeight::NORMAL),
            WeightRendering::OneFace
        );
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
                WeightRendering::between(&faces, wanted),
                WeightRendering::OneFace
            );
        }
        Ok(())
    }

    #[test]
    fn a_weight_between_the_end_of_a_weight_axis_and_a_heavier_face_shows_both() {
        let faces = vec![
            FontWeight::THIN..=FontWeight::MEDIUM,
            FontWeight::BOLD..=FontWeight::BOLD,
        ];
        assert_eq!(
            WeightRendering::between(&faces, FontWeight::NORMAL),
            WeightRendering::OneFace
        );
        assert_eq!(
            WeightRendering::between(&faces, FontWeight::SEMI_BOLD),
            halfway(FontWeight::MEDIUM, FontWeight::BOLD)
        );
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
        let mixed = Shaper::new(&variable_beside_static_faces()?)?;
        let only_static = Shaper::new(&static_test_faces()?)?;
        for wanted in [400.0, 550.0, 560.0] {
            assert_eq!(
                mixed.rendering_showing_weight(&at(wanted)?),
                WeightRendering::OneFace
            );
        }
        assert_eq!(
            only_static.rendering_showing_weight(&at(550.0)?),
            halfway(FontWeight::NORMAL, FontWeight::BOLD)
        );
        Ok(())
    }
}
