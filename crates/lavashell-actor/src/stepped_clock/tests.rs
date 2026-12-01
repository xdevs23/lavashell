// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};

const SECOND: Duration = Duration::from_secs(1);

fn counted_waiter(clock: &SteppedClock) -> (Box<dyn Waiter>, Arc<AtomicUsize>) {
    let wakes = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&wakes);
    let waiter = clock.waiter(Arc::new(move || {
        let _count_before_the_wake_is_not_needed = counted.fetch_add(1, Ordering::SeqCst);
    }));
    (waiter, wakes)
}

fn uncounted_waiter(clock: &SteppedClock) -> Box<dyn Waiter> {
    clock.waiter(Arc::new(|| ()))
}

#[test]
fn the_clock_moves_only_forward() {
    let clock = SteppedClock::default();
    clock.advance_to(SECOND);
    clock.advance_to(Duration::ZERO);
    assert_eq!(clock.now(), SECOND);
}

#[test]
fn the_clock_returns_the_earliest_deadline_among_the_waiters_on_it() {
    let clock = SteppedClock::default();
    let later = uncounted_waiter(&clock);
    let earlier = uncounted_waiter(&clock);
    let unbounded = uncounted_waiter(&clock);
    assert_eq!(later.wait_until(Some(2 * SECOND)), Timeout::Unbounded);
    assert_eq!(earlier.wait_until(Some(SECOND)), Timeout::Unbounded);
    assert_eq!(unbounded.wait_until(None), Timeout::Unbounded);
    assert_eq!(clock.next_deadline(), Some(SECOND));
}

#[test]
fn an_advance_wakes_only_the_waiters_whose_deadline_passed() {
    let clock = SteppedClock::default();
    let (due, due_wakes) = counted_waiter(&clock);
    let (ahead, ahead_wakes) = counted_waiter(&clock);
    assert_eq!(due.wait_until(Some(SECOND)), Timeout::Unbounded);
    assert_eq!(ahead.wait_until(Some(2 * SECOND)), Timeout::Unbounded);
    clock.advance_to(SECOND);
    assert_eq!(due_wakes.load(Ordering::SeqCst), 1);
    assert_eq!(ahead_wakes.load(Ordering::SeqCst), 0);
    assert_eq!(clock.next_deadline(), Some(2 * SECOND));
    assert_eq!(due.wait_until(Some(SECOND)), Timeout::Passed);
}

#[test]
fn a_dropped_waiter_leaves_the_clock() {
    let clock = SteppedClock::default();
    let earlier = uncounted_waiter(&clock);
    let later = uncounted_waiter(&clock);
    assert_eq!(earlier.wait_until(Some(SECOND)), Timeout::Unbounded);
    assert_eq!(later.wait_until(Some(2 * SECOND)), Timeout::Unbounded);
    drop(earlier);
    assert_eq!(clock.next_deadline(), Some(2 * SECOND));
}

#[test]
fn waiters_due_at_one_advance_wake_in_the_order_they_were_made() {
    let clock = SteppedClock::default();
    let woken = Arc::new(Mutex::new(Vec::new()));
    let logging = |name: &'static str| {
        let woken = Arc::clone(&woken);
        clock.waiter(Arc::new(move || lock_ignoring_poison(&woken).push(name)))
    };
    let (first, second) = (logging("first"), logging("second"));
    assert_eq!(second.wait_until(Some(SECOND)), Timeout::Unbounded);
    assert_eq!(first.wait_until(Some(SECOND)), Timeout::Unbounded);
    clock.advance_to(SECOND);
    assert_eq!(*lock_ignoring_poison(&woken), ["first", "second"]);
}
