// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use rustix::time::{ClockId, Timespec, clock_gettime};

#[test]
fn a_monotonic_clock_counts_on_from_the_reading_it_started_at() -> Result<(), TryFromIntError> {
    let start = Timespec {
        tv_sec: 5,
        tv_nsec: 0,
    };
    let clock = MonotonicClock::start_at(start)?;
    assert!(clock.now() >= Duration::from_secs(5));
    let waiter = clock.waiter(Arc::new(|| {}));
    assert_eq!(
        waiter.wait_until(Some(Duration::from_secs(5))),
        Timeout::Passed
    );
    Ok(())
}

#[test]
fn a_monotonic_clock_does_not_start_at_a_negative_reading() {
    let negative = Timespec {
        tv_sec: -1,
        tv_nsec: 0,
    };
    assert!(MonotonicClock::start_at(negative).is_err());
}

#[test]
fn a_started_monotonic_clock_matches_the_system_monotonic_reading() -> Result<(), TryFromIntError> {
    let before = Duration::try_from(clock_gettime(ClockId::Monotonic))?;
    let clock = MonotonicClock::start()?;
    let reading = clock.now();
    let after = Duration::try_from(clock_gettime(ClockId::Monotonic))?;
    assert!(before <= reading && reading <= after);
    Ok(())
}
