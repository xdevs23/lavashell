// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use lavashell_actor::{Closed, Merge, MergeEffect, Timeout, mailbox_on};
use std::thread;

const SECOND: Duration = Duration::from_secs(1);

#[derive(Debug, PartialEq)]
struct Number(u32);

impl Merge for Number {
    type Key = ();

    fn effect(&self) -> MergeEffect<()> {
        MergeEffect::Appends
    }
}

fn uncounted_waiter(clock: &VirtualClock) -> Box<dyn Waiter> {
    clock.waiter(Arc::new(|| ()))
}

#[test]
fn a_clock_without_receivers_is_idle() {
    assert_eq!(VirtualClock::default().next_deadline_when_idle(), None);
}

#[test]
fn the_clock_returns_a_deadline_once_the_busy_receiver_rests() {
    let clock = VirtualClock::default();
    let (_sender, receiver) = mailbox_on::<Number>(&clock);
    let waiter = uncounted_waiter(&clock);
    assert_eq!(waiter.wait_until(Some(SECOND)), Timeout::Unbounded);
    let idle = thread::spawn({
        let clock = clock.clone();
        move || clock.next_deadline_when_idle()
    });
    receiver.rest_if_empty();
    assert!(matches!(idle.join(), Ok(Some(deadline)) if deadline == SECOND));
}

#[test]
fn a_receiver_is_idle_once_it_rests_with_no_item_waiting() -> Result<(), Closed> {
    let clock = VirtualClock::default();
    let (sender, receiver) = mailbox_on(&clock);
    sender.push(Number(1))?;
    receiver.rest_if_empty();
    assert_eq!(receiver.take_arrived()?, [Number(1)]);
    receiver.rest_if_empty();
    assert_eq!(clock.next_deadline_when_idle(), None);
    Ok(())
}

#[test]
fn a_receiver_that_waits_in_take_is_idle_until_an_item_arrives() -> Result<(), Closed> {
    let clock = VirtualClock::default();
    let (sender, receiver) = mailbox_on(&clock);
    let taking = thread::spawn(move || receiver.take());
    assert_eq!(clock.next_deadline_when_idle(), None);
    sender.push(Number(1))?;
    assert!(matches!(taking.join(), Ok(Ok(items)) if items == [Number(1)]));
    Ok(())
}

#[test]
fn a_dropped_receiver_stops_counting_also_with_items_waiting() -> Result<(), Closed> {
    let clock = VirtualClock::default();
    let (sender, receiver) = mailbox_on(&clock);
    sender.push(Number(1))?;
    drop(receiver);
    assert_eq!(clock.next_deadline_when_idle(), None);
    Ok(())
}
