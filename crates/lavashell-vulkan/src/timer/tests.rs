// SPDX-License-Identifier: GPL-3.0-only
use super::{TickPeriod, Ticks};
use crate::Error;
use std::time::Duration;

const THIRTY_SIX_BIT_COUNTER: u64 = (1 << 36) - 1;

#[test]
fn a_span_counts_the_ticks_from_its_start_to_its_end_across_a_wrap_of_the_counter() {
    let before_the_wrap = Ticks(THIRTY_SIX_BIT_COUNTER - 2);
    assert!(matches!(
        Ticks::spanned(THIRTY_SIX_BIT_COUNTER, before_the_wrap, Ticks(5)),
        Ok(Ticks(8))
    ));
}

#[test]
fn a_span_whose_end_was_stamped_before_its_start_is_refused() {
    assert!(matches!(
        Ticks::spanned(THIRTY_SIX_BIT_COUNTER, Ticks(10), Ticks(5)),
        Err(Error::TimerSpanReversed)
    ));
}

#[test]
fn scaling_many_ticks_preserves_sub_nanosecond_and_fractional_periods() -> Result<(), Error> {
    let sub_nanosecond = TickPeriod::try_from(0.4_f32)?;
    assert_eq!(
        Ticks(200).duration(sub_nanosecond)?,
        Duration::from_nanos(80)
    );

    let fractional = TickPeriod::try_from(1.4_f32)?;
    assert_eq!(Ticks(200).duration(fractional)?, Duration::from_nanos(280));

    let nineteen_point_two_mhz = TickPeriod::try_from(52.083_f32)?;
    let expected = Duration::from_nanos(10_417);
    let actual = Ticks(200).duration(nineteen_point_two_mhz)?;
    assert!(actual.abs_diff(expected) <= Duration::from_nanos(1));
    Ok(())
}
