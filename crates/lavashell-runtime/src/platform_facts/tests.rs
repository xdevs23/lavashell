// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use lavashell_core::geometry::Color;
use std::panic::resume_unwind;
use std::sync::mpsc::{self, SendError};
use std::thread;

fn facts_in(foreground: Color) -> PlatformFacts {
    PlatformFacts {
        foreground,
        ..lavashell_test_fixtures::facts()
    }
}

const FIRST: Color = Color::rgb(0x0011_1111);
const SECOND: Color = Color::rgb(0x0022_2222);
const THIRD: Color = Color::rgb(0x0033_3333);

fn send_from_another_thread(
    sender: FactsSender,
    sent: impl IntoIterator<Item = PlatformFacts> + Send,
) -> Result<(), Error> {
    let sending = move || sent.into_iter().try_for_each(|facts| sender.send(facts));
    thread::scope(|scope| scope.spawn(sending).join()).unwrap_or_else(|panic| resume_unwind(panic))
}

fn wake_counter() -> (Outlet<()>, mpsc::Receiver<()>) {
    let (woken, wakes) = mpsc::channel();
    let wake = Outlet::new(move |()| woken.send(()).map_err(|SendError(())| Closed));
    (wake, wakes)
}

#[test]
fn facts_sent_before_the_views_connect_are_taken_once_they_connect() -> Result<(), Error> {
    let inbox = FactsInbox::default();
    send_from_another_thread(inbox.sender(), [facts_in(FIRST), facts_in(SECOND)])?;
    let (wake, wakes) = wake_counter();
    inbox.wake_on_arrival(wake);
    assert_eq!(wakes.try_iter().count(), 1);
    assert_eq!(inbox.take_latest(), Some(facts_in(SECOND)));
    assert_eq!(inbox.take_latest(), None);
    Ok(())
}

#[test]
fn a_burst_of_facts_wakes_the_views_once_and_leaves_only_the_latest() -> Result<(), Error> {
    let inbox = FactsInbox::default();
    let (wake, wakes) = wake_counter();
    inbox.wake_on_arrival(wake);
    assert_eq!(wakes.try_iter().count(), 1);
    let burst = [FIRST, SECOND, THIRD].map(facts_in);
    send_from_another_thread(inbox.sender(), burst.clone())?;
    send_from_another_thread(inbox.sender(), burst)?;
    assert_eq!(wakes.try_iter().count(), 1);
    assert_eq!(inbox.take_latest(), Some(facts_in(THIRD)));
    assert_eq!(inbox.take_latest(), None);
    Ok(())
}

#[test]
fn facts_sent_after_the_views_ended_fail_to_send() {
    let inbox = FactsInbox::default();
    let sender = inbox.sender();
    drop(inbox);
    assert_eq!(
        send_from_another_thread(sender, [facts_in(FIRST)]),
        Err(Error::SendFacts(Closed))
    );
}
