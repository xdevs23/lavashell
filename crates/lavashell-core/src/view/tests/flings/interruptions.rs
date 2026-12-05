// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::animation::{Easing, Motion, Tween};
use lavashell_enum_values::enum_with_values;
use std::time::Duration;

fn linear(ms: u64) -> Tween {
    Tween::new(Duration::from_millis(ms))
        .easing(Easing::Linear)
        .preserve_velocity(false)
}

fn flinging(touching: &mut Touching, scroll: &ScrollState) -> Result<Dp, TestError> {
    touching.swipe(10.dp(), 6, 60)?;
    touching.show(100)?;
    let caught = scroll.offset();
    assert!(scroll.is_moving() && caught > 60.dp() - SLOP);
    Ok(caught)
}

fn wheel(view: &mut View, delta: Dp) {
    view.input(InputEvent::Scroll {
        at: Point::new(50.dp(), 50.dp()),
        delta: Point::new(Dp::ZERO, delta),
    });
}

fn row_at(content: Dp) -> Option<usize> {
    (0_u32..).zip(0..ROWS).find_map(|(index, row)| {
        let top = ROW_HEIGHT * f64::from(index);
        (top <= content && content < top + ROW_HEIGHT).then_some(row)
    })
}

fn key(view: &mut View, key: Key) {
    view.input(InputEvent::Key { key, shift: false });
}

enum_with_values! {
    #[derive(Clone, Copy, Debug)]
    enum Interruption {
        Wheel,
        Down,
        PageDown,
        Jump,
    }

    const ALL;
}

impl Interruption {
    fn moved(self, view: &mut View, scroll: &ScrollState, caught: Dp) -> Dp {
        match self {
            Self::Wheel => {
                wheel(view, 40.dp());
                caught + 40.dp()
            }
            Self::Down => {
                key(view, Key::Down);
                caught + scroll.line()
            }
            Self::PageDown => {
                key(view, Key::PageDown);
                caught + scroll.page()
            }
            Self::Jump => {
                scroll.jump_to(100.dp());
                100.dp()
            }
        }
    }
}

#[test]
fn a_move_during_a_fling_starts_where_the_fling_is_and_ends_the_fling() -> TestResult {
    for interruption in Interruption::ALL {
        let scroll = ScrollState::new(Axis::Vertical);
        let mut touching = Touching::new(crate::platform::fixture::facts(), scroll.clone())?;
        touching.view.input(TAB);
        let caught = flinging(&mut touching, &scroll)?;
        let target = interruption.moved(&mut touching.view, &scroll, caught);
        assert_ne!(target, caught, "{interruption:?}");
        assert_eq!(scroll.offset(), target, "{interruption:?}");
        touching.settle(110, |touching| {
            assert_eq!(scroll.offset(), target, "{interruption:?}");
            assert_eq!(touching.content_shift()?, -target, "{interruption:?}");
            Ok(())
        })?;
    }
    Ok(())
}

#[test]
fn a_smooth_scroll_during_a_fling_moves_on_from_where_the_fling_is() -> TestResult {
    let scroll = ScrollState::new(Axis::Vertical);
    let mut touching = Touching::smooth(&scroll, linear(100))?;
    let caught = flinging(&mut touching, &scroll)?;
    wheel(&mut touching.view, 40.dp());
    let mut offsets = vec![caught];
    touching.settle(110, |_| {
        offsets.push(scroll.offset());
        Ok(())
    })?;
    assert!(offsets.windows(2).all(|pair| pair[1] >= pair[0]));
    assert!(offsets[1] < caught + 40.dp());
    assert_eq!(scroll.offset(), caught + 40.dp());
    Ok(())
}

#[test]
fn a_smooth_scroll_during_a_bounce_eases_the_content_back_from_where_it_shows() -> TestResult {
    let scroll = ScrollState::new(Axis::Vertical);
    let mut touching = Touching::smooth(&scroll, linear(100))?;
    scroll.jump_to(600.dp());
    touching.show(0)?;
    touching.swipe(10.dp(), 6, 60)?;
    let end = scroll.maximum();
    let mut ms = 70;
    while scroll.overscroll() < LIST_HEIGHT / 4.0 {
        touching.show(ms)?;
        ms += 10;
    }
    let passed = shown(&scroll);
    wheel(&mut touching.view, -40.dp());
    let mut positions = vec![passed];
    touching.settle(ms, |touching| {
        positions.push(-touching.content_shift()?);
        Ok(())
    })?;
    assert!(positions[1] > end);
    assert!(positions.windows(2).all(|pair| pair[1] <= pair[0]));
    assert_eq!(
        (scroll.offset(), scroll.overscroll()),
        (end - 40.dp(), Dp::ZERO)
    );
    Ok(())
}

#[test]
fn a_finger_that_catches_a_fling_drags_the_list_on_from_where_it_stopped() -> TestResult {
    let scroll = ScrollState::new(Axis::Vertical);
    let mut touching = Touching::new(crate::platform::fixture::facts(), scroll.clone())?;
    let caught = flinging(&mut touching, &scroll)?;
    let mut at = Point::new(50.dp(), 50.dp());
    let view = &mut touching.view;
    view.input(InputEvent::TouchDown(finger_at_millis(touch(2), at, 100)));
    touching.show(110)?;
    assert_eq!(scroll.offset(), caught);
    for step in 1..=3_u32 {
        let ms = 300 + u64::from(step) * 100;
        at = at.offset(Dp::ZERO, -10.dp());
        touching
            .view
            .input(InputEvent::TouchMove(finger_at_millis(touch(2), at, ms)));
        touching.show(ms)?;
        assert_eq!(scroll.offset(), caught + 10.dp() * f64::from(step));
    }
    let lift = finger_at_millis(touch(2), at, 700);
    touching.view.input(InputEvent::TouchUp(lift));
    touching.settle(700, |_| Ok(()))?;
    assert_eq!(scroll.offset(), caught + 30.dp());
    assert_eq!(touching.activated(), Vec::<usize>::new());
    Ok(())
}

#[test]
fn a_press_on_a_bouncing_list_activates_the_row_shown_under_it() -> TestResult {
    let scroll = ScrollState::new(Axis::Vertical);
    let mut touching = Touching::new(crate::platform::fixture::facts(), scroll.clone())?;
    scroll.jump_to(600.dp());
    touching.show(0)?;
    touching.swipe(10.dp(), 6, 60)?;
    let mut ms = 70;
    while scroll.overscroll() < LIST_HEIGHT / 4.0 {
        touching.show(ms)?;
        ms += 10;
    }
    let press = Point::new(50.dp(), 10.dp());
    let row = row_at(press.y + shown(&scroll)).required("a row under the press")?;
    assert_ne!(Some(row), row_at(press.y + scroll.offset()));
    press_and_release_at(&mut touching.view, press);
    assert_eq!(touching.activated(), [row]);
    Ok(())
}

#[test]
fn a_press_on_a_stretched_list_activates_the_row_shown_under_it() -> TestResult {
    let scroll = ScrollState::new(Axis::Vertical);
    let mut touching = Touching::new(crate::platform::fixture::facts(), scroll.clone())?;
    let from = Point::new(50.dp(), 10.dp());
    let view = &mut touching.view;
    view.input(InputEvent::TouchDown(finger_at_millis(touch(1), from, 0)));
    let pulled = from.offset(Dp::ZERO, 80.dp());
    view.input(InputEvent::TouchMove(finger_at_millis(
        touch(1),
        pulled,
        10,
    )));
    touching.show(10)?;
    let stretched = -scroll.overscroll();
    assert!(stretched > ROW_HEIGHT / 2.0);
    let press = Point::new(50.dp(), ROW_HEIGHT + stretched / 2.0);
    press_and_release_at(&mut touching.view, press);
    assert_eq!(touching.activated(), [0]);
    Ok(())
}

#[test]
fn a_fling_leaves_the_scroll_free_to_bind_its_smooth_scroll_to_any_motion() -> TestResult {
    let scroll = ScrollState::new(Axis::Vertical);
    let mut touching = Touching::new(crate::platform::fixture::facts(), scroll.clone())?;
    touching.swipe(10.dp(), 6, 60)?;
    touching.settle(70, |_| Ok(()))?;
    let rest = scroll.offset();
    assert!(rest > 60.dp() - SLOP);
    let other = Motion::default();
    scroll.smooth(&other, linear(100))?;
    scroll.scroll_by(-40.dp());
    assert_eq!(scroll.offset(), rest);
    other.advance(Duration::from_millis(100));
    assert_eq!(scroll.offset(), rest - 40.dp());
    Ok(())
}
