// SPDX-License-Identifier: GPL-3.0-only
use super::*;

#[test]
fn the_system_clock_waits_for_the_time_left_until_a_deadline() {
    let clock = SystemClock::start();
    let waiter = clock.waiter(Arc::new(|| {}));
    assert_eq!(waiter.wait_until(Some(Duration::ZERO)), Timeout::Passed);
    assert_eq!(waiter.wait_until(None), Timeout::Unbounded);
    let hour = Duration::from_secs(3600);
    let far = clock.now() + hour;
    assert!(matches!(waiter.wait_until(Some(far)), Timeout::After(left) if left <= hour));
}

#[test]
fn a_timeout_lasts_from_now_until_a_later_deadline() {
    let now = Duration::from_secs(5);
    let seconds = Duration::from_secs;
    assert_eq!(
        Timeout::until(Some(seconds(8)), now),
        Timeout::After(seconds(3))
    );
    assert_eq!(Timeout::until(Some(seconds(5)), now), Timeout::Passed);
    assert_eq!(Timeout::until(Some(seconds(4)), now), Timeout::Passed);
    assert_eq!(Timeout::until(None, now), Timeout::Unbounded);
}
