// SPDX-License-Identifier: GPL-3.0-only
use super::{DrawFailure, DrawingFailure};
use crate::test_programs::Dim;
use lavashell_core::prelude::NumberError;
use lavashell_draw::{CommandKind, DrawError, ProgramId, ScalarError};

#[test]
fn a_lowered_command_counts_under_the_failure_of_its_cause() {
    let lowered = DrawError::Lowering {
        command: CommandKind::FillPath,
        source: Box::new(DrawError::SingularTransform([0.0; 6])),
    };
    assert_eq!(
        DrawFailure::of(&lowered),
        DrawFailure::Drawing(DrawingFailure::SingularTransform)
    );
}

#[test]
fn a_refused_program_call_counts_as_a_program_failure_not_as_a_number() {
    let program = ProgramId::of::<Dim>();
    let parameters = DrawError::ProgramParameters {
        program,
        expected: 1,
        found: 3,
    };
    let unregistered = DrawError::UnregisteredProgram { program };
    assert_eq!(
        DrawFailure::of(&parameters),
        DrawFailure::Drawing(DrawingFailure::ProgramCallSize)
    );
    assert_eq!(
        DrawFailure::of(&unregistered),
        DrawFailure::Drawing(DrawingFailure::UnregisteredProgram)
    );
}

#[test]
fn a_negative_number_counts_as_outside_its_bounds_and_an_infinite_one_as_out_of_range() {
    assert_eq!(
        DrawFailure::of(&DrawError::NotNonNegative(-1.0)),
        DrawFailure::Drawing(DrawingFailure::NumberOutsideItsBounds)
    );
    assert_eq!(
        DrawFailure::from(NumberError::Negative),
        DrawFailure::Drawing(DrawingFailure::NumberOutsideItsBounds)
    );
    assert_eq!(
        DrawFailure::of(&DrawError::Scalar(ScalarError::NotFinite(f64::INFINITY))),
        DrawFailure::NumberRange
    );
}

#[test]
fn an_inverted_rect_counts_as_inverted() {
    let inverted = DrawError::InvertedRect {
        min_x: 4.0,
        min_y: 0.0,
        max_x: 2.0,
        max_y: 1.0,
    };
    assert_eq!(
        DrawFailure::of(&inverted),
        DrawFailure::Drawing(DrawingFailure::InvertedRect)
    );
}
