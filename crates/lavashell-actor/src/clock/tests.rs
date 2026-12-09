// SPDX-License-Identifier: GPL-3.0-only
use super::*;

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
