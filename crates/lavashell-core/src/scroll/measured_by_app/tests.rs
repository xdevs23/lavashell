// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::animation::{Motion, Tween};
use crate::reactive::{Phase, Scope};
use crate::test_error::TestResult;
use crate::units::{Dp, DpExt, NumberError};
use std::time::Duration;

fn scroll_lengths(viewport: Dp, content: Dp, line: Dp) -> Result<ScrollLengths, NumberError> {
    Ok(ScrollLengths {
        viewport: NonNegativeDp::try_new(viewport)?,
        content: NonNegativeDp::try_new(content)?,
        line: NonNegativeDp::try_new(line)?,
    })
}

#[test]
fn lengths_set_by_app_code_lie_along_the_axis_of_the_scroll_state() -> TestResult {
    let along = [
        (
            Axis::Vertical,
            Size::new(Dp::ZERO, 100.dp()),
            Size::new(Dp::ZERO, 400.dp()),
        ),
        (
            Axis::Horizontal,
            Size::new(100.dp(), Dp::ZERO),
            Size::new(400.dp(), Dp::ZERO),
        ),
    ];
    for (axis, viewport, content) in along {
        let (scroll, lengths) = ScrollState::measured_by_app(axis);
        lengths.set(scroll_lengths(100.dp(), 400.dp(), 20.dp())?)?;
        assert_eq!((scroll.viewport(), scroll.content()), (viewport, content));
        assert_eq!(
            (scroll.maximum(), scroll.line(), scroll.page()),
            (300.dp(), 20.dp(), 80.dp())
        );
    }
    Ok(())
}

#[test]
fn content_that_shrinks_or_a_viewport_that_grows_pulls_the_offset_back_for_good() -> TestResult {
    let (scroll, lengths) = ScrollState::measured_by_app(Axis::Vertical);
    lengths.set(scroll_lengths(100.dp(), 400.dp(), 20.dp())?)?;
    scroll.jump_to(300.dp());
    lengths.set(scroll_lengths(100.dp(), 250.dp(), 20.dp())?)?;
    assert_eq!(scroll.offset(), 150.dp());
    lengths.set(scroll_lengths(200.dp(), 250.dp(), 20.dp())?)?;
    assert_eq!(scroll.offset(), 50.dp());
    lengths.set(scroll_lengths(300.dp(), 250.dp(), 20.dp())?)?;
    assert_eq!((scroll.maximum(), scroll.offset()), (Dp::ZERO, Dp::ZERO));
    lengths.set(scroll_lengths(100.dp(), 400.dp(), 20.dp())?)?;
    assert_eq!(scroll.offset(), Dp::ZERO);
    Ok(())
}

#[test]
fn content_that_shrinks_under_a_smooth_scroll_ends_it_at_the_new_end() -> TestResult {
    let (scroll, lengths) = ScrollState::measured_by_app(Axis::Vertical);
    lengths.set(scroll_lengths(100.dp(), 400.dp(), 20.dp())?)?;
    let motion = Motion::default();
    scroll.smooth(&motion, Tween::new(Duration::from_millis(100)))?;
    scroll.scroll_by(300.dp());
    lengths.set(scroll_lengths(100.dp(), 200.dp(), 20.dp())?)?;
    motion.advance(Duration::from_millis(100));
    assert_eq!(scroll.offset(), 100.dp());
    lengths.set(scroll_lengths(100.dp(), 400.dp(), 20.dp())?)?;
    assert_eq!(scroll.offset(), 100.dp());
    Ok(())
}

#[test]
fn an_empty_viewport_scrolls_through_all_content_a_line_per_page() -> TestResult {
    let (scroll, lengths) = ScrollState::measured_by_app(Axis::Vertical);
    lengths.set(scroll_lengths(Dp::ZERO, 400.dp(), 20.dp())?)?;
    assert_eq!((scroll.maximum(), scroll.page()), (400.dp(), 20.dp()));
    scroll.jump_to(500.dp());
    assert_eq!(scroll.offset(), 400.dp());
    Ok(())
}

#[test]
fn lengths_set_again_unchanged_leave_their_readers_clean() -> TestResult {
    let (scroll, lengths) = ScrollState::measured_by_app(Axis::Vertical);
    let measured = scroll_lengths(100.dp(), 400.dp(), 20.dp())?;
    lengths.set(measured)?;
    scroll.jump_to(120.dp());
    let s = Scope::default();
    let read = s.track(Phase::Composition, || {
        (
            scroll.viewport(),
            scroll.content(),
            scroll.line(),
            scroll.offset(),
        )
    });
    assert_eq!(read.3, 120.dp());
    lengths.set(measured)?;
    assert!(!s.is_dirty());
    lengths.set(scroll_lengths(100.dp(), 500.dp(), 20.dp())?)?;
    assert!(s.is_dirty());
    Ok(())
}

#[test]
fn lengths_set_while_a_phase_is_tracked_leave_it_independent_of_the_offset() -> TestResult {
    let (scroll, lengths) = ScrollState::measured_by_app(Axis::Vertical);
    let measured = scroll_lengths(100.dp(), 400.dp(), 20.dp())?;
    let s = Scope::default();
    s.track(Phase::Layout, || lengths.set(measured))?;
    scroll.jump_to(50.dp());
    assert!(!s.is_dirty());
    Ok(())
}

#[test]
fn a_scroll_container_cannot_measure_a_scroll_state_whose_lengths_app_code_sets() -> TestResult {
    let (scroll, lengths) = ScrollState::measured_by_app(Axis::Vertical);
    lengths.set(scroll_lengths(100.dp(), 400.dp(), 20.dp())?)?;
    assert_eq!(
        scroll.publish(
            Size::new(50.dp(), 50.dp()),
            Size::new(50.dp(), 900.dp()),
            14.dp()
        ),
        Err(ScrollError::MeasuredByApp)
    );
    assert_eq!(
        (scroll.viewport(), scroll.content(), scroll.line()),
        (
            Size::new(Dp::ZERO, 100.dp()),
            Size::new(Dp::ZERO, 400.dp()),
            20.dp()
        )
    );
    Ok(())
}

#[test]
fn an_offset_refused_since_the_last_lengths_fails_the_next_lengths_once() -> TestResult {
    let (scroll, lengths) = ScrollState::measured_by_app(Axis::Vertical);
    let measured = scroll_lengths(100.dp(), 400.dp(), 20.dp())?;
    lengths.set(measured)?;
    scroll.jump_to(40.dp());
    scroll.jump_to(Dp::new(f64::NAN));
    assert_eq!(
        lengths.set(measured),
        Err(ScrollError::Jump(NumberError::NotFinite))
    );
    assert_eq!(scroll.offset(), 40.dp());
    assert_eq!(lengths.set(measured), Ok(()));
    Ok(())
}
