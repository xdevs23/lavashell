// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::failure::DrawFailure;
use crate::test_error::TestError;
use crate::test_font::{probe_style, test_font};
use lavashell_core::prelude::{TextMeasurer, TextSpan};

const LABEL: &str = "Brightness";

fn counted_by_its_misplaced_span() -> TextStyle<Dp> {
    TextStyle {
        spans: vec![TextSpan {
            range: 0..LABEL.len() + 1,
            weight: None,
            italic: false,
            family: None,
        }],
        ..probe_style()
    }
}

#[test]
fn a_surface_keeps_its_paragraphs_while_other_surfaces_lay_out_text() -> Result<(), TestError> {
    let failures = Failures::default();
    let layouts = || failures.count(DrawFailure::MisplacedTextSpan);
    let mut shaper = Shaper::recording_into(&test_font()?, failures.clone())?;
    let (first, others) = (SurfaceId::numbered(1), [2, 3].map(SurfaceId::numbered));
    let label = counted_by_its_misplaced_span();
    let _measured = shaper.surface(first).measure(LABEL, &label, Dp::INFINITY);
    assert_eq!(layouts(), 1);
    for surface in others {
        for frame in 0_u16..3 {
            shaper.start_frame(surface);
            let width = Dp::new(300.0 + f64::from(frame));
            let _other_text = shaper
                .surface(surface)
                .measure("Contrast", &probe_style(), width);
        }
    }
    shaper.start_frame(first);
    let _measured_again = shaper.surface(first).measure(LABEL, &label, Dp::INFINITY);
    assert_eq!(layouts(), 1);
    let _on_another_surface = shaper
        .surface(others[0])
        .measure(LABEL, &label, Dp::INFINITY);
    assert_eq!(layouts(), 2);
    Ok(())
}

#[test]
fn a_text_beyond_what_shaping_addresses_and_used_up_face_ids_count_apart_from_numbers_out_of_range()
{
    let too_long = lavashell_draw_text::TextError::TextTooLong { length: usize::MAX };
    let used_up = lavashell_draw_text::TextError::FaceIdsUsedUp;
    assert_eq!(failure_of(&too_long), DrawFailure::TextTooLong);
    assert_eq!(failure_of(&used_up), DrawFailure::FaceIds);
}
