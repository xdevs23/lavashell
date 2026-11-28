// SPDX-License-Identifier: GPL-3.0-only
use super::*;

const CONDENSED: f32 = 75.0;
const EXPANDED: f32 = 125.0;

fn face(width: f32, slope: Slope, weight: f32) -> FaceTraits {
    FaceTraits {
        weight: Span::Fixed(weight),
        width: Span::Fixed(width),
        slopes: Slopes::fixed(slope),
    }
}

fn upright(weight: f32) -> FaceTraits {
    face(NORMAL_WIDTH, Slope::Upright, weight)
}

fn closest(faces: &[FaceTraits], wanted: FaceStyle) -> Option<usize> {
    (faces.iter().enumerate())
        .min_by_key(|(_, face)| face.closeness(wanted))
        .map(|(index, _)| index)
}

fn weighing(weight: f32) -> FaceStyle {
    FaceStyle {
        weight: FaceWeight::new(weight),
        ..FaceStyle::default()
    }
}

fn slanted(slope: Slope) -> FaceStyle {
    FaceStyle {
        slope,
        ..FaceStyle::default()
    }
}

#[test]
fn a_weight_from_400_to_500_matches_heavier_faces_up_to_500_then_lighter_then_heavier() {
    let faces = [upright(300.0), upright(500.0), upright(600.0)];
    assert_eq!(closest(&faces, weighing(450.0)), Some(1));
    let faces = [upright(300.0), upright(600.0)];
    assert_eq!(closest(&faces, weighing(450.0)), Some(0));
    assert_eq!(closest(&[upright(600.0)], weighing(450.0)), Some(0));
}

#[test]
fn a_weight_below_400_matches_lighter_faces_first_and_above_500_heavier_faces_first() {
    let faces = [upright(200.0), upright(350.0), upright(400.0)];
    assert_eq!(closest(&faces, weighing(300.0)), Some(0));
    let faces = [upright(500.0), upright(800.0), upright(900.0)];
    assert_eq!(closest(&faces, weighing(700.0)), Some(1));
}

#[test]
fn a_weight_inside_the_weight_axis_of_a_face_matches_it_exactly() {
    let variable = FaceTraits {
        weight: Span::Axis {
            min: 100.0,
            max: 900.0,
        },
        ..upright(400.0)
    };
    assert_eq!(
        closest(&[upright(550.0), variable], weighing(550.0)),
        Some(0)
    );
    assert_eq!(
        closest(&[upright(560.0), variable], weighing(550.0)),
        Some(1)
    );
    assert_eq!(variable.weight.variable_value(950.0), Some(900.0));
    assert_eq!(upright(400.0).weight.variable_value(550.0), None);
}

#[test]
fn italic_matches_oblique_then_upright_and_upright_matches_oblique_then_italic() {
    let italic = face(NORMAL_WIDTH, Slope::Italic, 400.0);
    let oblique = face(NORMAL_WIDTH, Slope::Oblique, 400.0);
    let roman = upright(400.0);
    assert_eq!(closest(&[roman, oblique], slanted(Slope::Italic)), Some(1));
    assert_eq!(
        closest(&[roman, oblique, italic], slanted(Slope::Italic)),
        Some(2)
    );
    assert_eq!(closest(&[roman, italic], slanted(Slope::Oblique)), Some(1));
    assert_eq!(
        closest(&[italic, oblique], slanted(Slope::Upright)),
        Some(1)
    );
}

#[test]
fn a_face_with_an_italic_or_slant_axis_matches_italic_or_oblique_exactly() {
    let italic_axis = FaceTraits {
        slopes: Slopes {
            italic_axis: true,
            ..Slopes::fixed(Slope::Upright)
        },
        ..upright(400.0)
    };
    let slant_axis = FaceTraits {
        slopes: Slopes {
            slant_axis: Some(Span::Axis {
                min: -10.0,
                max: 0.0,
            }),
            ..Slopes::fixed(Slope::Upright)
        },
        ..upright(400.0)
    };
    let oblique = face(NORMAL_WIDTH, Slope::Oblique, 400.0);
    assert_eq!(
        closest(&[oblique, italic_axis], slanted(Slope::Italic)),
        Some(1)
    );
    assert_eq!(
        closest(&[italic_axis, slant_axis], slanted(Slope::Oblique)),
        Some(1)
    );
    assert_eq!(slant_axis.slopes.oblique_slant(), Some(-10.0));
}

#[test]
fn faces_narrower_than_normal_match_before_wider_faces() {
    let at = |width| face(width, Slope::Upright, 400.0);
    let faces = [at(EXPANDED), at(CONDENSED)];
    assert_eq!(closest(&faces, FaceStyle::default()), Some(1));
    let faces = [at(CONDENSED), at(NORMAL_WIDTH)];
    assert_eq!(closest(&faces, FaceStyle::default()), Some(1));
}

#[test]
fn width_matches_before_slant_and_slant_before_weight() {
    let faces = [
        face(CONDENSED, Slope::Upright, 400.0),
        face(NORMAL_WIDTH, Slope::Italic, 900.0),
    ];
    assert_eq!(closest(&faces, FaceStyle::default()), Some(1));
    let faces = [
        face(NORMAL_WIDTH, Slope::Italic, 400.0),
        face(NORMAL_WIDTH, Slope::Upright, 900.0),
    ];
    assert_eq!(closest(&faces, FaceStyle::default()), Some(1));
}

#[test]
fn equally_close_faces_match_the_first_registered() {
    let faces = [upright(600.0), upright(600.0)];
    assert_eq!(closest(&faces, weighing(400.0)), Some(0));
}
