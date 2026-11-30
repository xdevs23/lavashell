// SPDX-License-Identifier: GPL-3.0-only
use super::*;

#[test]
fn a_first_unfinished_frame_after_the_frame_being_drawn_is_refused() {
    assert!(matches!(
        FramesInFlight::new(3, 4),
        Err(DrawError::UnfinishedFrameAfterTheDrawnOne {
            drawing: 3,
            first_unfinished: 4
        })
    ));
}

#[test]
fn frames_from_the_first_unfinished_one_on_may_still_be_read() -> Result<(), DrawError> {
    let frames = FramesInFlight::new(4, 2)?;
    assert!(!frames.may_still_read(1));
    assert!(frames.may_still_read(2));
    assert!(frames.may_still_read(4));
    Ok(())
}
