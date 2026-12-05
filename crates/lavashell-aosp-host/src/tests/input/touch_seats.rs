// SPDX-License-Identifier: GPL-3.0-only
use crate::host::AospError;
use crate::input::{Motion, MotionEvent, MouseAction, TouchSeats};
use crate::tests::motion::{down, finger, hovering, mouse};
use lavashell_platform::OutputId;

const FIRST: OutputId = OutputId(1);
const SECOND: OutputId = OutputId(2);

fn touch_on_seat(seat: i64) -> MotionEvent {
    MotionEvent::touch(seat, down(0, finger(0, 1.0, 1.0)))
}

fn seat_of(event: &MotionEvent) -> Option<i64> {
    match event.0 {
        Motion::Touch { seat, .. } => Some(seat),
        Motion::Mouse(_) => None,
    }
}

fn assigned_seats(
    seats: &mut TouchSeats,
    reported: impl IntoIterator<Item = (OutputId, i64)>,
) -> Result<Vec<Option<i64>>, AospError> {
    (reported.into_iter())
        .map(|(output, seat)| Ok(seat_of(&seats.assign(output, touch_on_seat(seat))?)))
        .collect()
}

#[test]
fn the_same_seat_reported_for_two_screens_becomes_two_seats_that_repeat_on_each_screen()
-> Result<(), AospError> {
    let mut seats = TouchSeats::default();
    let reported = [FIRST, SECOND, FIRST, SECOND].map(|output| (output, 5));
    let assigned = assigned_seats(&mut seats, reported)?;
    assert_eq!(assigned[0], assigned[2]);
    assert_eq!(assigned[1], assigned[3]);
    assert_ne!(assigned[0], assigned[1]);
    Ok(())
}

#[test]
fn two_seats_reported_for_one_screen_become_two_seats() -> Result<(), AospError> {
    let mut seats = TouchSeats::default();
    let assigned = assigned_seats(&mut seats, [(FIRST, 5), (FIRST, 6)])?;
    assert_ne!(assigned[0], assigned[1]);
    Ok(())
}

#[test]
fn only_the_seat_of_a_touch_changes() -> Result<(), AospError> {
    let mut seats = TouchSeats::default();
    let assigned = seats.assign(SECOND, touch_on_seat(5))?;
    let seat = seat_of(&assigned);
    assert_eq!(
        Some(assigned),
        seat.map(|seat| MotionEvent(Motion::Touch {
            seat,
            action: down(0, finger(0, 1.0, 1.0)),
        }))
    );
    Ok(())
}

#[test]
fn a_mouse_event_passes_unchanged() -> Result<(), AospError> {
    let mut seats = TouchSeats::default();
    let moved = mouse(MouseAction::Move(hovering(1.0, 1.0)));
    assert_eq!(seats.assign(FIRST, moved.clone())?, moved);
    Ok(())
}

#[test]
fn a_screen_forgotten_and_reported_again_gets_a_seat_that_was_never_used() -> Result<(), AospError>
{
    let mut seats = TouchSeats::default();
    let before = assigned_seats(&mut seats, [(FIRST, 5), (SECOND, 5)])?;
    seats.forget(FIRST);
    let after = assigned_seats(&mut seats, [(FIRST, 5)])?;
    assert_ne!(after[0], before[0]);
    assert_ne!(after[0], before[1]);
    Ok(())
}
