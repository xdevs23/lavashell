// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::latinime::vocabulary::KeyCasing;

fn percent(ten_thousandths: i32) -> Percent {
    Percent::from_ten_thousandths(ten_thousandths)
}

fn share(percent: i32) -> Width {
    Width::Share(Percent::from_percent(percent))
}

fn spans(slots: &[Slot]) -> Vec<(bool, Percent)> {
    (slots.iter())
        .map(|slot| (slot.key.is_some(), slot.span))
        .collect()
}

#[test]
fn a_gap_before_a_key_becomes_a_spacer_and_a_negative_position_counts_from_the_right()
-> Result<(), RowError> {
    let mut row = Row::new(Some(share(10)), KeyCasing::FollowsShift)?;
    row.push(Some(Key::Delete), None, None)?;
    row.push(Some(Key::Delete), Some(Percent::from_percent(20)), None)?;
    row.push(
        Some(Key::Delete),
        Some(Percent::from_percent(-15)),
        Some(Width::FillRight),
    )?;
    assert_eq!(
        spans(&row.finish()?),
        [
            (true, Percent::from_percent(10)),
            (false, Percent::from_percent(10)),
            (true, Percent::from_percent(10)),
            (false, Percent::from_percent(55)),
            (true, Percent::from_percent(15)),
        ]
    );
    Ok(())
}

#[test]
fn a_key_placed_on_the_keys_before_it_fails() -> Result<(), RowError> {
    let mut row = Row::new(Some(share(30)), KeyCasing::FollowsShift)?;
    row.push(Some(Key::Delete), None, None)?;
    assert!(matches!(
        row.push(Some(Key::Delete), Some(Percent::from_percent(20)), None),
        Err(RowError::Overlap { .. })
    ));
    Ok(())
}

#[test]
fn an_include_gives_its_width_to_the_keys_inside_it_until_it_ends() -> Result<(), RowError> {
    let mut row = Row::new(Some(share(10)), KeyCasing::FollowsShift)?;
    let entered = row.enter_include(None, Some(share(20)), KeyCasing::FollowsShift)?;
    row.push(Some(Key::Delete), None, None)?;
    row.leave_include(entered);
    row.push(Some(Key::Delete), None, None)?;
    assert_eq!(
        spans(&row.finish()?),
        [
            (true, Percent::from_percent(20)),
            (true, Percent::from_percent(10))
        ]
    );
    Ok(())
}

#[test]
fn a_row_past_the_right_edge_by_the_rounding_of_its_widths_ends_at_the_edge() -> Result<(), RowError>
{
    let mut row = Row::new(Some(Width::Share(percent(90_910))), KeyCasing::FollowsShift)?;
    for _ in 0..11 {
        row.push(Some(Key::Delete), None, None)?;
    }
    let slots = row.finish()?;
    let total: Percent = slots.iter().map(|slot| slot.span).sum();
    assert_eq!(total, Percent::WHOLE);
    assert_eq!(slots.last().map(|slot| slot.span), Some(percent(90_900)));
    Ok(())
}

#[test]
fn a_row_past_the_right_edge_by_more_than_rounding_fails() -> Result<(), RowError> {
    let mut row = Row::new(Some(share(30)), KeyCasing::FollowsShift)?;
    for _ in 0..4 {
        row.push(Some(Key::Delete), None, None)?;
    }
    assert!(matches!(row.finish(), Err(RowError::TooWide { .. })));
    Ok(())
}
